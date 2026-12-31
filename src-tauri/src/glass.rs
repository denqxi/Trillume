//! Frosted glass: Windows blurs behind the window, and a region cuts it to the pill.

use windows::{
    System::DispatcherQueueController,
    UI::Composition::{
        CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, Desktop::DesktopWindowTarget,
        InsetClip,
    },
    Win32::{
        Foundation::HWND,
        Graphics::{
            Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute},
            Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn},
        },
        System::WinRT::{
            Composition::ICompositorDesktopInterop, CreateDispatcherQueueController, DQTAT_COM_NONE,
            DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
        },
    },
    core::Interface,
};
use windows_numerics::Vector2;

/// Physical screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn intersect(self, other: Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x + self.w).min(other.x + other.w);
        let bottom = (self.y + self.h).min(other.y + other.h);
        Rect { x, y, w: (right - x).max(0), h: (bottom - y).max(0) }
    }
}

/// Draws the blur under the page. Keep it alive as long as the windows.
pub struct Glass {
    compositor: Compositor,
    _queue: Option<DispatcherQueueController>,
}

/// The frosted backing of one window.
pub struct Pane {
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    limit: InsetClip,
    shape: CompositionRoundedRectangleGeometry,
}

impl Glass {
    /// Call on the main thread, which runs the compositor.
    pub fn new() -> windows::core::Result<Self> {
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // Fails when the thread already has a queue, which works just as well.
        let _queue = unsafe { CreateDispatcherQueueController(options) }.ok();
        Ok(Self { compositor: Compositor::new()?, _queue })
    }

    pub fn pane(&self, hwnd: HWND) -> windows::core::Result<Pane> {
        let full = Vector2 { X: 1.0, Y: 1.0 };
        let on: i32 = 1;
        let target = unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const on).cast(), 4)?;
            let interop: ICompositorDesktopInterop = self.compositor.cast()?;
            interop.CreateDesktopWindowTarget(hwnd, false)?
        };
        let root = self.compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(full)?;
        let limit = self.compositor.CreateInsetClip()?;
        root.SetClip(&limit)?;

        let blur = self.compositor.CreateSpriteVisual()?;
        blur.SetRelativeSizeAdjustment(full)?;
        blur.SetBrush(&self.compositor.CreateHostBackdropBrush()?)?;
        let shape = self.compositor.CreateRoundedRectangleGeometry()?;
        blur.SetClip(&self.compositor.CreateGeometricClipWithGeometry(&shape)?)?;
        root.Children()?.InsertAtTop(&blur)?;
        target.SetRoot(&root)?;
        Ok(Pane { _target: target, _root: root, limit, shape })
    }
}

impl Pane {
    /// Round the blur to the pill and hide whatever is outside `bounds`.
    pub fn clip(&self, pill: Rect, bounds: Rect, radius: f32) -> windows::core::Result<()> {
        let seen = pill.intersect(bounds);
        let (w, h) = (pill.w as f32, pill.h as f32);
        self.shape.SetSize(Vector2 { X: w, Y: h })?;
        self.shape.SetCornerRadius(Vector2 { X: radius, Y: radius })?;
        self.limit.SetLeftInset((seen.x - pill.x) as f32)?;
        self.limit.SetTopInset((seen.y - pill.y) as f32)?;
        self.limit.SetRightInset((pill.x + pill.w - seen.x - seen.w) as f32)?;
        self.limit.SetBottomInset((pill.y + pill.h - seen.y - seen.h) as f32)
    }
}

/// Cut the page itself to the part of the pill inside `bounds`.
pub fn clip(hwnd: HWND, pill: Rect, bounds: Rect) {
    let seen = pill.intersect(bounds);
    let (x, y) = (seen.x - pill.x, seen.y - pill.y);
    unsafe {
        let region = CreateRectRgn(x, y, x + seen.w, y + seen.h);
        // Windows owns the region once this succeeds.
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Rect = Rect { x: 0, y: 0, w: 100, h: 60 };

    #[test]
    fn intersect_keeps_the_shared_part() {
        let b = Rect { x: 50, y: 0, w: 100, h: 60 };
        assert_eq!(A.intersect(b), Rect { x: 50, y: 0, w: 50, h: 60 });
    }

    #[test]
    fn intersect_of_separate_rects_is_empty() {
        let b = Rect { x: 300, y: 0, w: 100, h: 60 };
        assert_eq!(A.intersect(b).w, 0);
    }
}
