//! Writes the compiled resource (`.res`) file the MSVC linker puts in each executable: the app
//! icon as icon group 1 (`docs/design/tray.md` › The app icon) and the version information
//! (`docs/design/release.md` › Version info). Used by `build.rs` (through `#[path]`) and
//! unit-tested here; not part of the library otherwise.
//!
//! An `.ico` file is a directory (`ICONDIR`, one 16-byte `ICONDIRENTRY` per image, each with the
//! image's file offset) followed by the images (PNG or DIB). A `.res` file is a list of resources,
//! each a 32-byte header and its data padded to 4 bytes, after an empty first resource. An icon
//! becomes one `RT_ICON` per image, and an `RT_GROUP_ICON` directory whose 14-byte entries name
//! those `RT_ICON` ids instead of offsets. The version information is one `RT_VERSION` resource,
//! a tree of nodes (`VS_VERSIONINFO`): each node's lengths, type and UTF-16 key, then its value
//! and its children, each starting on a 4-byte boundary.

/// `RT_ICON`: one image.
const RT_ICON: u16 = 3;
/// `RT_GROUP_ICON`: the directory of an icon's images.
const RT_GROUP_ICON: u16 = 14;
/// The group's id: `MAKEINTRESOURCE(1)` in `src/win32/tray.rs`, and the icon Explorer shows.
const ICON_GROUP_ID: u16 = 1;
/// `MOVEABLE | DISCARDABLE`, as `rc.exe` writes for icons; `| PURE` for the group.
const ICON_FLAGS: u16 = 0x1010;
const GROUP_FLAGS: u16 = 0x1030;
/// `LANG_NEUTRAL`: found whatever the user's language.
const LANGUAGE: u16 = 0;
/// `RT_VERSION`, and `VS_VERSION_INFO`, the id `rc.exe` gives it.
const RT_VERSION: u16 = 16;
const VERSION_ID: u16 = 1;
/// `MOVEABLE | PURE`, as `rc.exe` writes for version information.
const VERSION_FLAGS: u16 = 0x0030;
/// The string table's language and code page: US English (`0x0409`), UTF-16 (`1200`).
const TRANSLATION: [u16; 2] = [0x0409, 1200];

/// The `.res` bytes for the icon in `ico`, or what is wrong with it.
pub fn ico_to_res(ico: &[u8]) -> Result<Vec<u8>, String> {
    let images = parse_ico(ico)?;
    let mut res = Vec::new();
    // Every .res file starts with an empty resource of type 0, name 0.
    push_resource(&mut res, 0, 0, 0, &[]);
    let mut group = Vec::with_capacity(6 + 14 * images.len());
    group.extend_from_slice(&0u16.to_le_bytes()); // reserved
    group.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    group.extend_from_slice(&u16::try_from(images.len()).unwrap_or(0).to_le_bytes());
    for (id, image) in (1u16..).zip(&images) {
        push_resource(&mut res, RT_ICON, id, ICON_FLAGS, image.data);
        group.extend_from_slice(&image.entry[..8]); // width .. bit count, as in the file
        group.extend_from_slice(&u32::try_from(image.data.len()).unwrap_or(0).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    push_resource(&mut res, RT_GROUP_ICON, ICON_GROUP_ID, GROUP_FLAGS, &group);
    Ok(res)
}

/// What one executable's version information says.
pub struct VersionInfo<'a> {
    /// `major.minor.patch` (Cargo's version); a `-pre` or `+build` suffix is kept in the text but
    /// not in the numbers.
    pub version: &'a str,
    /// The name Task Manager shows for the process.
    pub description: &'a str,
    /// The executable's file name, such as `ktwm.exe`.
    pub file_name: &'a str,
    pub copyright: &'a str,
}

/// The `RT_VERSION` resource for `info`, to append to the bytes of [`ico_to_res`].
pub fn version_res(info: &VersionInfo) -> Result<Vec<u8>, String> {
    let [major, minor, patch] = version_numbers(info.version)?;
    let ms = (u32::from(major) << 16) | u32::from(minor);
    let ls = u32::from(patch) << 16;
    let fixed: Vec<u8> = [
        0xFEEF_04BD, // signature
        0x0001_0000, // structure version 1.0
        ms,          // file version
        ls,
        ms, // product version
        ls,
        0x3F,        // flags mask
        0,           // flags: not debug, not pre-release, not patched
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,           // subtype
        0,           // date
        0,
    ]
    .iter()
    .flat_map(|dword: &u32| dword.to_le_bytes())
    .collect();
    let strings = [
        ("FileDescription", info.description),
        ("FileVersion", info.version),
        ("InternalName", info.file_name.trim_end_matches(".exe")),
        ("LegalCopyright", info.copyright),
        ("OriginalFilename", info.file_name),
        ("ProductName", "ktwm"),
        ("ProductVersion", info.version),
    ]
    .iter()
    .map(|(key, text)| node(key, Value::Text(text), &[]))
    .collect::<Result<Vec<_>, _>>()?;
    let table_key = format!("{:04X}{:04X}", TRANSLATION[0], TRANSLATION[1]);
    let table = node(&table_key, Value::None, &strings)?;
    let translation: Vec<u8> = TRANSLATION.iter().flat_map(|w| w.to_le_bytes()).collect();
    let children = [
        node("StringFileInfo", Value::None, &[table])?,
        node(
            "VarFileInfo",
            Value::None,
            &[node("Translation", Value::Binary(&translation), &[])?],
        )?,
    ];
    let root = node("VS_VERSION_INFO", Value::Binary(&fixed), &children)?;
    let mut res = Vec::new();
    push_resource(&mut res, RT_VERSION, VERSION_ID, VERSION_FLAGS, &root);
    Ok(res)
}

/// `1.2.3` from `1.2.3`, `1.2.3-beta.1` or `1.2.3+build`.
fn version_numbers(version: &str) -> Result<[u16; 3], String> {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let numbers: Vec<u16> = core
        .split('.')
        .map(|part| {
            part.parse()
                .map_err(|_| format!("version {version:?}: not a number"))
        })
        .collect::<Result<_, _>>()?;
    numbers
        .try_into()
        .map_err(|_| format!("version {version:?}: not major.minor.patch"))
}

/// A version node's value: binary bytes (`wType` 0), text (`wType` 1, its length in UTF-16 units
/// with the terminating zero), or nothing.
enum Value<'a> {
    Binary(&'a [u8]),
    Text(&'a str),
    None,
}

/// One version node: `wLength`, `wValueLength`, `wType`, the key ending in a zero, then the value
/// and each child on a 4-byte boundary. `wLength` covers everything but padding after the end.
fn node(key: &str, value: Value, children: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let mut out = vec![0; 6];
    out.extend(utf16z(key));
    out.resize(out.len().next_multiple_of(4), 0);
    let (value_len, kind) = match value {
        Value::Binary(bytes) => {
            out.extend_from_slice(bytes);
            (bytes.len(), 0u16)
        }
        Value::Text(text) => {
            let text = utf16z(text);
            out.extend_from_slice(&text);
            (text.len() / 2, 1)
        }
        Value::None => (0, 1),
    };
    for child in children {
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend_from_slice(child);
    }
    let too_long = || format!("version information {key:?} is too long");
    let len = u16::try_from(out.len()).map_err(|_| too_long())?;
    let value_len = u16::try_from(value_len).map_err(|_| too_long())?;
    out[0..2].copy_from_slice(&len.to_le_bytes());
    out[2..4].copy_from_slice(&value_len.to_le_bytes());
    out[4..6].copy_from_slice(&kind.to_le_bytes());
    Ok(out)
}

/// `text` in UTF-16LE, ending in a zero.
fn utf16z(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// One image of an `.ico` file: its directory entry (with `planes` set to 1 when the file left
/// it 0, as some editors do) and its bytes.
struct Image<'a> {
    entry: [u8; 16],
    data: &'a [u8],
}

fn parse_ico(ico: &[u8]) -> Result<Vec<Image<'_>>, String> {
    let word = |at: usize| {
        ico.get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let dword = |at: usize| {
        ico.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    if word(0) != Some(0) || word(2) != Some(1) {
        return Err("not an .ico file".into());
    }
    let count = usize::from(word(4).unwrap_or(0));
    if count == 0 {
        return Err("the .ico file holds no images".into());
    }
    (0..count)
        .map(|i| {
            let at = 6 + 16 * i;
            let mut entry: [u8; 16] = ico
                .get(at..at + 16)
                .and_then(|e| e.try_into().ok())
                .ok_or_else(|| format!("image {}: directory entry cut short", i + 1))?;
            if entry[4..6] == [0, 0] {
                entry[4] = 1;
            }
            let (size, offset) = (dword(at + 8), dword(at + 12));
            let data = size
                .zip(offset)
                .and_then(|(size, offset)| ico.get(offset..offset.checked_add(size)?))
                .filter(|data| !data.is_empty())
                .ok_or_else(|| format!("image {}: data outside the file", i + 1))?;
            Ok(Image { entry, data })
        })
        .collect()
}

/// Appends one resource: the 32-byte header (ordinal type and name), then `data` padded to 4.
fn push_resource(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    let size = u32::try_from(data.len()).unwrap_or(0);
    res.extend_from_slice(&size.to_le_bytes()); // DataSize
    res.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
    for ordinal in [kind, name] {
        res.extend_from_slice(&0xFFFFu16.to_le_bytes());
        res.extend_from_slice(&ordinal.to_le_bytes());
    }
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&flags.to_le_bytes()); // MemoryFlags
    res.extend_from_slice(&LANGUAGE.to_le_bytes()); // LanguageId
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(data);
    res.resize(res.len().next_multiple_of(4), 0);
}

#[cfg(test)]
mod tests {
    use super::{
        ICON_GROUP_ID, RT_GROUP_ICON, RT_ICON, RT_VERSION, VersionInfo, ico_to_res, version_res,
    };

    /// An `.ico` with images of the given sizes and contents.
    fn ico(images: &[(u8, &[u8])]) -> Vec<u8> {
        let mut file = vec![0, 0, 1, 0, images.len() as u8, 0];
        let mut offset = 6 + 16 * images.len();
        for (side, data) in images {
            file.extend_from_slice(&[*side, *side, 0, 0, 0, 0, 32, 0]);
            file.extend_from_slice(&(data.len() as u32).to_le_bytes());
            file.extend_from_slice(&(offset as u32).to_le_bytes());
            offset += data.len();
        }
        for (_, data) in images {
            file.extend_from_slice(data);
        }
        file
    }

    /// The resources in a `.res` file: (type, name, flags, data).
    fn resources(res: &[u8]) -> Vec<(u16, u16, u16, Vec<u8>)> {
        let word = |at: usize| u16::from_le_bytes([res[at], res[at + 1]]);
        let dword =
            |at: usize| u32::from_le_bytes([res[at], res[at + 1], res[at + 2], res[at + 3]]);
        let mut out = Vec::new();
        let mut at = 0;
        while at < res.len() {
            let size = dword(at) as usize;
            assert_eq!(dword(at + 4), 32, "header size");
            assert_eq!((word(at + 8), word(at + 12)), (0xFFFF, 0xFFFF), "ordinals");
            let data = res[at + 32..at + 32 + size].to_vec();
            out.push((word(at + 10), word(at + 14), word(at + 20), data));
            at += (32 + size).next_multiple_of(4);
        }
        assert_eq!(at, res.len(), "padded to 4 bytes");
        out
    }

    #[test]
    fn each_image_becomes_an_icon_and_the_group_names_them() {
        let res = ico_to_res(&ico(&[(16, b"sixteen"), (32, b"thirty-two!")])).unwrap_or_default();
        let list = resources(&res);
        assert_eq!(list.len(), 4);
        assert_eq!(list[0], (0, 0, 0, Vec::new()), "the empty first resource");
        assert_eq!(list[1], (RT_ICON, 1, 0x1010, b"sixteen".to_vec()));
        assert_eq!(list[2], (RT_ICON, 2, 0x1010, b"thirty-two!".to_vec()));
        let (kind, name, flags, group) = &list[3];
        assert_eq!(
            (*kind, *name, *flags),
            (RT_GROUP_ICON, ICON_GROUP_ID, 0x1030)
        );
        #[rustfmt::skip]
        assert_eq!(group, &[
            0, 0, 1, 0, 2, 0,
            // 16x16, planes set to 1, 32 bpp, 7 bytes, RT_ICON 1
            16, 16, 0, 0, 1, 0, 32, 0, 7, 0, 0, 0, 1, 0,
            32, 32, 0, 0, 1, 0, 32, 0, 11, 0, 0, 0, 2, 0,
        ]);
    }

    #[test]
    fn the_project_icon_converts() {
        let res = ico_to_res(include_bytes!("../assets/ktwm.ico")).unwrap_or_default();
        let list = resources(&res);
        let icons = list.iter().filter(|r| r.0 == RT_ICON).count();
        assert!(icons >= 1, "{icons} images");
        assert_eq!(
            list.last().map(|r| (r.0, r.1)),
            Some((RT_GROUP_ICON, ICON_GROUP_ID))
        );
    }

    #[test]
    fn broken_files_are_refused() {
        assert!(ico_to_res(b"").is_err());
        assert!(ico_to_res(b"\x89PNG\r\n\x1a\n").is_err());
        assert!(ico_to_res(&ico(&[])).is_err(), "no images");
        let mut cut = ico(&[(16, b"sixteen")]);
        cut.truncate(cut.len() - 1);
        assert!(ico_to_res(&cut).is_err(), "image data cut short");
        assert!(
            ico_to_res(&[0, 0, 1, 0, 1, 0, 16]).is_err(),
            "entry cut short"
        );
    }

    /// A version node read back: key, `wType`, value bytes, children.
    #[derive(Debug)]
    struct Node {
        key: String,
        kind: u16,
        value: Vec<u8>,
        children: Vec<Node>,
    }

    impl Node {
        fn child(&self, key: &str) -> &Node {
            let found = self.children.iter().find(|c| c.key == key);
            found.unwrap_or_else(|| panic!("{}: no child {key:?}", self.key))
        }

        /// A text value, without its terminating zero.
        fn text(&self) -> String {
            let units: Vec<u16> = self
                .value
                .chunks(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            assert_eq!(units.last(), Some(&0), "{}: ends in a zero", self.key);
            String::from_utf16_lossy(&units[..units.len() - 1])
        }
    }

    /// Reads one node, checking that its length covers exactly its value and children.
    fn parse(data: &[u8]) -> Node {
        let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
        let (len, value_len, kind) = (word(0), word(2), word(4) as u16);
        assert_eq!(len, data.len(), "wLength");
        let mut at = 6;
        let mut key = Vec::new();
        while word(at) != 0 {
            key.push(word(at) as u16);
            at += 2;
        }
        at = (at + 2).next_multiple_of(4);
        let value_bytes = if kind == 1 { value_len * 2 } else { value_len };
        let value = data[at..at + value_bytes].to_vec();
        at += value_bytes;
        let mut children = Vec::new();
        while at.next_multiple_of(4) < len {
            at = at.next_multiple_of(4);
            let child_len = word(at);
            children.push(parse(&data[at..at + child_len]));
            at += child_len;
        }
        assert_eq!(at, len, "children end where the node does");
        Node {
            key: String::from_utf16_lossy(&key),
            kind,
            value,
            children,
        }
    }

    fn info(version: &str) -> VersionInfo<'_> {
        VersionInfo {
            version,
            description: "ktwm",
            file_name: "ktwm.exe",
            copyright: "Copyright (c) 2026 Someone",
        }
    }

    #[test]
    fn the_version_resource_holds_the_fixed_info_and_the_strings() {
        let res = version_res(&info("1.2.3")).unwrap_or_default();
        let list = resources(&res);
        assert_eq!(list.len(), 1);
        let (kind, name, _, data) = &list[0];
        assert_eq!((*kind, *name), (RT_VERSION, 1));
        let root = parse(data);
        assert_eq!((root.key.as_str(), root.kind), ("VS_VERSION_INFO", 0));
        let dword = |i: usize| {
            u32::from_le_bytes([
                root.value[4 * i],
                root.value[4 * i + 1],
                root.value[4 * i + 2],
                root.value[4 * i + 3],
            ])
        };
        assert_eq!(root.value.len(), 52, "VS_FIXEDFILEINFO");
        assert_eq!(dword(0), 0xFEEF_04BD, "signature");
        assert_eq!(
            (dword(2), dword(3)),
            (0x0001_0002, 0x0003_0000),
            "file version"
        );
        assert_eq!(
            (dword(4), dword(5)),
            (0x0001_0002, 0x0003_0000),
            "product version"
        );
        assert_eq!(dword(9), 1, "an application");

        let table = root.child("StringFileInfo").child("040904B0");
        let text = |key: &str| table.child(key).text();
        assert_eq!(text("FileDescription"), "ktwm");
        assert_eq!(text("FileVersion"), "1.2.3");
        assert_eq!(text("ProductVersion"), "1.2.3");
        assert_eq!(text("ProductName"), "ktwm");
        assert_eq!(text("InternalName"), "ktwm");
        assert_eq!(text("OriginalFilename"), "ktwm.exe");
        assert_eq!(text("LegalCopyright"), "Copyright (c) 2026 Someone");

        let translation = root.child("VarFileInfo").child("Translation");
        assert_eq!(translation.kind, 0);
        assert_eq!(
            translation.value,
            [0x09, 0x04, 0xB0, 0x04],
            "0x0409, code page 1200"
        );
    }

    #[test]
    fn a_version_suffix_stays_in_the_text_but_not_the_numbers() {
        let res = version_res(&info("0.1.0-beta.2")).unwrap_or_default();
        let root = parse(&resources(&res)[0].3);
        assert_eq!(&root.value[8..12], 0x0000_0001u32.to_le_bytes(), "0.1");
        assert_eq!(&root.value[12..16], 0u32.to_le_bytes(), "0.0");
        let table = root.child("StringFileInfo").child("040904B0");
        assert_eq!(table.child("FileVersion").text(), "0.1.0-beta.2");
    }

    #[test]
    fn a_version_that_is_not_three_numbers_is_refused() {
        for version in ["", "1.2", "1.2.3.4", "1.x.3", "70000.0.0"] {
            assert!(version_res(&info(version)).is_err(), "{version:?}");
        }
    }
}
