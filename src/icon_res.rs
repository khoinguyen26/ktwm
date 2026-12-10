//! Turns an `.ico` file into a compiled resource (`.res`) file holding it as icon group 1, for
//! the MSVC linker to put in both executables (`docs/design/tray.md` › The app icon). Used by
//! `build.rs` (through `#[path]`) and unit-tested here; not part of the library otherwise.
//!
//! An `.ico` file is a directory (`ICONDIR`, one 16-byte `ICONDIRENTRY` per image, each with the
//! image's file offset) followed by the images (PNG or DIB). A `.res` file is a list of resources,
//! each a 32-byte header and its data padded to 4 bytes, after an empty first resource. An icon
//! becomes one `RT_ICON` per image, and an `RT_GROUP_ICON` directory whose 14-byte entries name
//! those `RT_ICON` ids instead of offsets.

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
    use super::{ICON_GROUP_ID, RT_GROUP_ICON, RT_ICON, ico_to_res};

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
}
