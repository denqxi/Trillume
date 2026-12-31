//! What an app offers when its taskbar button is right-clicked: tasks such as "New
//! window", and recent or frequent items. Windows documents no way to read the tasks, so
//! this reads the files the apps' lists are kept in. When their format changes, the lists
//! turn up empty.
use crate::pins::{self, take_string};
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Storage::EnhancedStorage::{PKEY_AppUserModel_IsDestListSeparator, PKEY_Title},
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistStream, IStream,
            StructuredStorage::PropVariantToStringAlloc,
        },
        UI::Shell::{
            ADLT_FREQUENT, ADLT_RECENT, APPDOCLISTTYPE, ApplicationDocumentLists,
            Common::IObjectArray, IApplicationDocumentLists, IShellItem, IShellLinkW,
            PropertiesSystem::IPropertyStore, SHCreateMemStream, SHLoadIndirectString,
            SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY, ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    /// Empty for a Store app, which gets the arguments itself.
    pub file: String,
    pub arguments: String,
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Group {
    /// The app's own list: a heading and its items.
    Named(String, Vec<Item>),
    /// A list Windows keeps for the app.
    Frequent,
    Recent,
    Tasks(Vec<Item>),
}

pub const TASKS: &str = "Tasks";

/// Headings with their items, in the app's order.
pub fn read(id: &str) -> Vec<(String, Vec<Item>)> {
    pins::init_com();
    let folder = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_default();
    let file = folder.join(r"Microsoft\Windows\Recent\CustomDestinations").join(file_name(id));
    let mut groups = std::fs::read(file).map(|file| parse(&file)).unwrap_or_default();
    if groups.is_empty() {
        // Without a list of its own, an app gets the one Windows keeps.
        groups.push(if id == "Microsoft.Windows.Explorer" { Group::Frequent } else { Group::Recent });
    }
    groups
        .into_iter()
        .map(|group| match group {
            Group::Named(name, items) => (name, items),
            Group::Frequent => ("Frequent".into(), kept_by_windows(id, ADLT_FREQUENT)),
            Group::Recent => ("Recent".into(), kept_by_windows(id, ADLT_RECENT)),
            Group::Tasks(items) => (TASKS.into(), items),
        })
        .map(|(name, mut items)| {
            if name != TASKS {
                items.truncate(MOST_ITEMS);
            }
            (name, items)
        })
        .filter(|(_, items)| !items.is_empty())
        .collect()
}

/// As many as Windows shows.
const MOST_ITEMS: usize = 10;

/// The file name for an app id: a CRC-64 of its uppercase UTF-16 text.
fn file_name(id: &str) -> String {
    const POLYNOMIAL: u64 = 0x92C6_4265_D321_39A4;
    let hash = id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes).fold(u64::MAX, |hash, byte| {
        (0..8).fold(hash ^ u64::from(byte), |h, _| if h & 1 == 1 { (h >> 1) ^ POLYNOMIAL } else { h >> 1 })
    });
    format!("{hash:x}.customDestinations-ms")
}

/// Reads until the end or the first thing it does not understand.
fn parse(file: &[u8]) -> Vec<Group> {
    let mut groups = vec![];
    if let Some(stream) = unsafe { SHCreateMemStream(Some(file)) } {
        let _ = read_groups(&stream, &mut groups);
    }
    groups
}

fn read_groups(stream: &IStream, groups: &mut Vec<Group>) -> Option<()> {
    const VERSION: u32 = 2;
    const END: u32 = 0xBABF_FBAB;
    let number = || bytes::<4>(stream).map(u32::from_le_bytes);
    (number()? == VERSION).then_some(())?;
    let count = number()?;
    number()?;
    for _ in 0..count {
        let group = match number()? {
            0 => {
                let length = u16::from_le_bytes(bytes::<2>(stream)?);
                let mut name = vec![];
                for _ in 0..length {
                    name.push(u16::from_le_bytes(bytes::<2>(stream)?));
                }
                let name = readable(&String::from_utf16_lossy(&name));
                Group::Named(name, read_items(stream, number()?)?)
            }
            1 => match number()? {
                1 => Group::Frequent,
                2 => Group::Recent,
                _ => return None,
            },
            2 => Group::Tasks(read_items(stream, number()?)?),
            _ => return None,
        };
        (number()? == END).then_some(())?;
        groups.push(group);
    }
    Some(())
}

fn read_items(stream: &IStream, count: u32) -> Option<Vec<Item>> {
    let mut items = vec![];
    for _ in 0..count {
        let bytes = bytes::<16>(stream)?;
        let [a, b, c, d, e, f, g, h, rest @ ..] = bytes;
        let id = GUID {
            data1: u32::from_le_bytes([a, b, c, d]),
            data2: u16::from_le_bytes([e, f]),
            data3: u16::from_le_bytes([g, h]),
            data4: rest,
        };
        // Anything but a shortcut has an unknown length, so nothing after it can be read.
        (id == ShellLink).then_some(())?;
        let link: IShellLinkW = unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.cast::<IPersistStream>().ok()?.Load(stream).ok()?;
            link
        };
        items.extend(from_link(&link));
    }
    Some(items)
}

fn bytes<const N: usize>(stream: &IStream) -> Option<[u8; N]> {
    let mut into = [0u8; N];
    let mut read = 0;
    let _ = unsafe { stream.Read(into.as_mut_ptr().cast(), N as u32, Some(&mut read)) };
    (read as usize == N).then_some(into)
}

/// `None` for a separator.
fn from_link(link: &IShellLinkW) -> Option<Item> {
    let store = link.cast::<IPropertyStore>().ok();
    let property = |key: &PROPERTYKEY| unsafe {
        let value = store.as_ref()?.GetValue(key).ok()?;
        take_string(PropVariantToStringAlloc(&value).ok()?)
    };
    if property(&PKEY_AppUserModel_IsDestListSeparator).is_some_and(|value| value != "0") {
        return None;
    }
    let text = |get: &dyn Fn(&mut [u16]) -> windows::core::Result<()>| {
        let mut into = [0u16; 2048];
        let _ = get(&mut into);
        let end = into.iter().position(|&u| u == 0).unwrap_or(0);
        String::from_utf16_lossy(&into[..end])
    };
    let file = text(&|into| unsafe { link.GetPath(into, std::ptr::null_mut(), 0) });
    let name = property(&PKEY_Title).map(|title| readable(&title)).unwrap_or_else(|| {
        PathBuf::from(&file).file_stem().unwrap_or_default().to_string_lossy().into_owned()
    });
    (!name.is_empty()).then(|| Item {
        name,
        file,
        arguments: text(&|into| unsafe { link.GetArguments(into) }),
        folder: text(&|into| unsafe { link.GetWorkingDirectory(into) }),
    })
}

/// Names can point into a program's own translations, as in `@shell32.dll,-22912`.
fn readable(name: &str) -> String {
    if !name.starts_with('@') {
        return name.into();
    }
    let mut into = [0u16; 512];
    match unsafe { SHLoadIndirectString(&HSTRING::from(name), &mut into, None) } {
        Ok(()) => String::from_utf16_lossy(&into[..into.iter().position(|&u| u == 0).unwrap_or(0)]),
        Err(_) => String::new(),
    }
}

fn kept_by_windows(id: &str, kind: APPDOCLISTTYPE) -> Vec<Item> {
    let list = || -> windows::core::Result<Vec<Item>> {
        unsafe {
            let lists: IApplicationDocumentLists =
                CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
            lists.SetAppID(&HSTRING::from(id))?;
            let found: IObjectArray = lists.GetList(kind, MOST_ITEMS as u32)?;
            let mut items = vec![];
            for i in 0..found.GetCount()? {
                if let Ok(link) = found.GetAt::<IShellLinkW>(i) {
                    items.extend(from_link(&link));
                } else if let Ok(item) = found.GetAt::<IShellItem>(i) {
                    let text = |form| item.GetDisplayName(form).ok().and_then(take_string);
                    if let (Some(name), Some(file)) =
                        (text(SIGDN_NORMALDISPLAY), text(SIGDN_DESKTOPABSOLUTEPARSING))
                    {
                        items.push(Item { name, file, arguments: String::new(), folder: String::new() });
                    }
                }
            }
            Ok(items)
        }
    };
    list().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{STREAM_SEEK_SET, StructuredStorage::CreateStreamOnHGlobal};

    #[test]
    fn app_ids_become_file_names() {
        // Known from real PCs.
        assert_eq!(file_name("Chrome"), "5d696d521de238c3.customDestinations-ms");
        assert_eq!(file_name("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a.customDestinations-ms");
        assert_eq!(file_name("chrome"), file_name("CHROME"));
    }

    fn number(n: u32) -> Vec<u8> {
        n.to_le_bytes().to_vec()
    }

    /// A shortcut as Windows writes it into these files.
    fn shortcut(file: &str, arguments: &str) -> Vec<u8> {
        pins::init_com();
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(file)).unwrap();
            link.SetArguments(&HSTRING::from(arguments)).unwrap();
            let stream = CreateStreamOnHGlobal(Default::default(), true).unwrap();
            link.cast::<IPersistStream>().unwrap().Save(&stream, true).unwrap();
            stream.Seek(0, STREAM_SEEK_SET, None).unwrap();
            let mut bytes = vec![0u8; 1 << 16];
            let mut read = 0;
            let _ = stream.Read(bytes.as_mut_ptr().cast(), bytes.len() as u32, Some(&mut read));
            bytes.truncate(read as usize);
            let id = [0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
            [id.to_vec(), bytes].concat()
        }
    }

    fn sample() -> Vec<u8> {
        let notepad = r"C:\Windows\notepad.exe";
        let end = number(0xbabffbab);
        let name: Vec<u8> = "Pages".encode_utf16().flat_map(u16::to_le_bytes).collect();
        [
            [number(2), number(3), number(0)].concat(),
            [number(0), 5u16.to_le_bytes().to_vec(), name, number(1), shortcut(notepad, "page"), end.clone()].concat(),
            [number(1), number(2), end.clone()].concat(),
            [number(2), number(2), shortcut(notepad, "--one"), shortcut(notepad, "--two"), end].concat(),
        ]
        .concat()
    }

    #[test]
    fn a_list_comes_back_in_order() {
        let groups = parse(&sample());
        let arguments = |items: &[Item]| items.iter().map(|i| i.arguments.clone()).collect::<Vec<_>>();
        let [Group::Named(name, pages), Group::Recent, Group::Tasks(tasks)] = &groups[..] else {
            panic!("{groups:?}")
        };
        assert_eq!((name.as_str(), arguments(pages)), ("Pages", vec!["page".to_string()]));
        assert_eq!(arguments(tasks), ["--one", "--two"]);
        assert!(tasks[0].file.eq_ignore_ascii_case(r"C:\Windows\notepad.exe"));
        assert!(!tasks[0].name.is_empty());
    }

    #[test]
    fn a_damaged_list_gives_what_came_before_the_damage() {
        let whole = sample();
        for end in (0..whole.len()).step_by(7) {
            assert!(parse(&whole[..end]).len() <= 3);
        }
        assert_eq!(parse(b"nonsense that is long enough to read"), []);
        let mut huge = whole.clone();
        huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse(&huge).len(), 3);
    }

    #[test]
    #[ignore = "reads this PC"]
    fn prints_what_chrome_offers() {
        for id in ["Chrome", "Microsoft.VisualStudioCode", "Microsoft.Windows.Explorer", "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"] {
            println!("== {id}");
            for (heading, items) in read(id) {
                // Names of pages and files are private; only their number is printed.
                let tasks = heading == TASKS;
                let shown: Vec<_> = items.iter().map(|i| if tasks { i.name.as_str() } else { "..." }).collect();
                println!("  {heading}: {shown:?} files given: {}", items.iter().filter(|i| !i.file.is_empty()).count());
            }
        }
    }
}
