//! The user's Windows taskbar pins. Windows documents no API for this.
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, IPersistFile, STGM_READ,
                StructuredStorage::PropVariantToStringAlloc,
            },
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW},
        },
        UI::Shell::{
            IShellItem, IShellLinkW, PropertiesSystem::IPropertyStore, SHCreateItemFromParsingName,
            SIGDN_NORMALDISPLAY, ShellLink,
        },
    },
    core::{HSTRING, Interface, PWSTR, w},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub name: String,
    pub aumid: Option<String>,
    pub exe: Option<String>,
    pub launch: String,
}

/// Shortcut names (from `files`) and Store app ids, in taskbar order.
fn parse_order(blob: &[u8], files: &[&str]) -> Vec<String> {
    let mut found: Vec<(usize, String)> = Vec::new();
    for file in files {
        let bytes: Vec<u8> = file.encode_utf16().flat_map(u16::to_le_bytes).collect();
        if let Some(at) = blob.windows(bytes.len()).position(|part| part == bytes) {
            found.push((at, file.to_string()));
        }
    }
    for offset in 0..2.min(blob.len()) {
        let units: Vec<u16> =
            blob[offset..].as_chunks::<2>().0.iter().map(|&b| u16::from_le_bytes(b)).collect();
        let mut start = 0;
        for part in units.split(|&u| !is_id_unit(u)) {
            let id = String::from_utf16_lossy(part);
            if is_store_id(&id) && !found.iter().any(|(_, seen)| *seen == id) {
                found.push((offset + start * 2, id));
            }
            start += part.len() + 1;
        }
    }
    found.sort();
    found.into_iter().map(|(_, name)| name).collect()
}

fn is_id_unit(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|b| b.is_ascii_alphanumeric() || b"._-!".contains(&b))
}

/// Store app ids look like `Name_8wekyb3d8bbwe!App`.
fn is_store_id(id: &str) -> bool {
    let Some((family, app)) = id.split_once('!') else { return false };
    let Some((name, publisher)) = family.rsplit_once('_') else { return false };
    !name.is_empty() && publisher.len() == 13 && !app.is_empty()
}

/// Whether a pin still leads anywhere.
fn usable(exe: Option<&str>, aumid: Option<&str>) -> bool {
    match exe {
        Some(exe) => Path::new(exe).exists(),
        None => aumid.is_some(),
    }
}

/// The shell calls here and in `apps` and `icons` need COM on their thread.
pub fn init_com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

pub fn app_id(store: &IPropertyStore) -> Option<String> {
    unsafe {
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        take_string(PropVariantToStringAlloc(&value).ok()?)
    }
}

pub fn take_string(raw: PWSTR) -> Option<String> {
    let text = unsafe { raw.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(raw.0 as *const _)) };
    text.filter(|t| !t.is_empty())
}

fn favorites() -> Option<Vec<u8>> {
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband");
    let mut size = 0;
    unsafe {
        let get = |data, size| {
            RegGetValueW(HKEY_CURRENT_USER, key, w!("Favorites"), RRF_RT_REG_BINARY, None, data, Some(size))
        };
        get(None, &mut size).ok().ok()?;
        let mut data = vec![0u8; size as usize];
        get(Some(data.as_mut_ptr().cast()), &mut size).ok().ok()?;
        data.truncate(size as usize);
        Some(data)
    }
}

fn from_shortcut(path: &Path) -> Option<Pin> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut target = [0u16; 1024];
        let _ = link.GetPath(&mut target, std::ptr::null_mut(), 0);
        let end = target.iter().position(|&u| u == 0).unwrap_or(0);
        let mut exe = Some(String::from_utf16_lossy(&target[..end])).filter(|t| !t.is_empty());
        let aumid = link.cast().ok().and_then(|store| app_id(&store));
        // File Explorer's own shortcut names no program.
        if exe.is_none() && aumid.as_deref() == Some("Microsoft.Windows.Explorer") {
            exe = Some(format!(r"{}\explorer.exe", std::env::var("WINDIR").ok()?));
        }
        usable(exe.as_deref(), aumid.as_deref()).then_some(())?;
        Some(Pin {
            name: path.file_stem()?.to_string_lossy().into_owned(),
            aumid,
            exe,
            launch: path.to_string_lossy().into_owned(),
        })
    }
}

fn from_store_id(id: &str) -> Option<Pin> {
    let launch = format!(r"shell:AppsFolder\{id}");
    // Fails when the app is no longer installed.
    let name = unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(&launch), None).ok()?;
        take_string(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)?
    };
    Some(Pin { name, aumid: Some(id.into()), exe: None, launch })
}

/// The pins in taskbar order, or `None` when Windows' data cannot be read.
pub fn read() -> Option<Vec<Pin>> {
    init_com();
    let blob = favorites()?;
    let folder = PathBuf::from(std::env::var_os("APPDATA")?)
        .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut files: Vec<String> = std::fs::read_dir(&folder)
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.to_lowercase().ends_with(".lnk"))
        .collect();
    files.sort();
    let names: Vec<&str> = files.iter().map(String::as_str).collect();
    let mut order = parse_order(&blob, &names);
    order.extend(files.iter().filter(|f| !order.contains(f)).cloned().collect::<Vec<_>>());
    let pin = |name: &String| {
        if files.contains(name) { from_shortcut(&folder.join(name)) } else { from_store_id(name) }
    };
    Some(order.iter().filter_map(pin).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(names: &[&str], lead: &[u8]) -> Vec<u8> {
        let mut out = lead.to_vec();
        for name in names {
            out.extend([0x00, 0x00, 0x14, 0xFF]);
            out.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
            out.extend([0x00, 0x00]);
        }
        out
    }

    #[test]
    fn shortcut_names_come_out_in_order_at_any_offset() {
        let names = ["File Explorer.lnk", "Google Chrome.lnk", "File Explorer.lnk"];
        let files = ["Google Chrome.lnk", "File Explorer.lnk"];
        for lead in [&[1u8, 2][..], &[1u8][..]] {
            assert_eq!(parse_order(&blob(&names, lead), &files), ["File Explorer.lnk", "Google Chrome.lnk"]);
        }
    }

    #[test]
    fn a_blob_without_shortcuts_gives_nothing() {
        assert!(parse_order(&[], &["a.lnk"]).is_empty());
        assert!(parse_order(&[7, 0, 255, 3, 9], &["a.lnk"]).is_empty());
    }

    #[test]
    fn store_apps_are_found_between_shortcuts() {
        let id = "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
        for lead in [&[1u8, 2][..], &[1u8][..]] {
            let data = blob(&["B.lnk", id, "A.lnk"], lead);
            assert_eq!(parse_order(&data, &["A.lnk", "B.lnk"]), ["B.lnk", id, "A.lnk"]);
        }
    }

    #[test]
    fn a_pin_to_a_missing_program_is_not_usable() {
        assert!(!usable(Some(r"C:\no\such\program.exe"), Some("Gone")));
        assert!(!usable(None, None));
        assert!(usable(None, Some("Some.App")));
        assert!(usable(std::env::current_exe().unwrap().to_str(), None));
    }

    #[test]
    #[ignore = "reads this PC"]
    fn prints_real_pins() {
        println!("{:#?}", read());
    }
}
