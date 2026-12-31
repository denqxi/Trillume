//! The hidden tray icons flyout of the Windows taskbar.
use crate::glass::Rect;
use windows::{
    Win32::{
        Foundation::HWND,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Variant::VARIANT,
        },
        UI::{
            Accessibility::{
                CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
                UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_InvokePatternId,
            },
            WindowsAndMessaging::{
                FindWindowExW, FindWindowW, GetWindowRect, IsWindowVisible, SWP_NOACTIVATE, SWP_NOSIZE,
                SWP_NOZORDER, SetWindowPos,
            },
        },
    },
    core::{BSTR, w},
};

/// Press the taskbar's own "Show hidden icons" arrow. Windows has no direct call for
/// this, and Win+B only highlights the arrow.
pub fn toggle_hidden_icons() -> windows::core::Result<()> {
    crate::pins::init_com();
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None)?;
        let content = FindWindowExW(Some(bar), None, w!("Windows.UI.Input.InputSite.WindowClass"), None)
            .or_else(|_| {
                let bridge = FindWindowExW(
                    Some(bar), None, w!("Windows.UI.Composition.DesktopWindowContentBridge"), None,
                )?;
                FindWindowExW(Some(bridge), None, w!("Windows.UI.Input.InputSite.WindowClass"), None)
            })?;
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let text = |value: &str| VARIANT::from(BSTR::from(value));
        // The arrow is the first plain tray button; its name changes with the language.
        let class =
            automation.CreatePropertyCondition(UIA_ClassNamePropertyId, &text("SystemTray.NormalButton"))?;
        let id = automation.CreatePropertyCondition(UIA_AutomationIdPropertyId, &text("SystemTrayIcon"))?;
        let arrow = automation
            .ElementFromHandle(content)?
            .FindFirst(TreeScope_Descendants, &automation.CreateAndCondition(&class, &id)?)?;
        arrow.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?.Invoke()
    }
}

fn flyout_window() -> Option<HWND> {
    unsafe {
        let hwnd = FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok()?;
        IsWindowVisible(hwnd).as_bool().then_some(hwnd)
    }
}

/// Where the open flyout is, if it is open.
pub fn flyout() -> Option<Rect> {
    let hwnd = flyout_window()?;
    let mut r = Default::default();
    unsafe { GetWindowRect(hwnd, &mut r) }.ok()?;
    Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}

pub fn move_flyout((x, y): (i32, i32)) {
    if let Some(hwnd) = flyout_window() {
        let flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER;
        let _ = unsafe { SetWindowPos(hwnd, None, x, y, 0, 0, flags) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "opens the real flyout"]
    fn the_flyout_opens_and_closes() {
        let wait = || std::thread::sleep(std::time::Duration::from_millis(600));
        assert_eq!(flyout(), None);
        toggle_hidden_icons().unwrap();
        wait();
        println!("{:?}", flyout());
        assert!(flyout().is_some());
        toggle_hidden_icons().unwrap();
        wait();
        assert_eq!(flyout(), None);
    }
}
