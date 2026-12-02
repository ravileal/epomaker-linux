//! The Fn layer: `GET_FN` (`0x90`) and the shape each family gives it.
//!
//! Both families read the Fn keymap as eight 64-byte pages and concatenate them
//! into a 512-byte layer, exactly like `GET_KEYMATRIX` — but they do **not**
//! agree on the header, which is why this lives in its own module:
//!
//! | family | request after the opcode | source |
//! |---|---|---|
//! | gen2 | `[os, profile, 0xFF, page]` | `base_1ce4de03.pretty.js:1336-1345` |
//! | yc500 | `[profile, page]` | `ycbase_f756a515.pretty.js:300-311` |
//!
//! The gen2 body is the keymap body with an OS byte in front:
//! `i[1] = this._解码fnSys(e), i[2] = t, i[3] = 255, i[4] = n`
//! (`1338`), and the `0xFF` is the same sentinel the matrix request carries at
//! byte 2. The yc500 base never grew the OS byte: `s[1] = t, s[2] = n`
//! (`305`, `308`).
//!
//! The OS byte is **not** `Os::code()`: the vendor's `_解码fnSys` returns
//! `win 0, mac 1, android 3, ios 2` (`1322-1335`), swapping the last two. See
//! [`Os::vendor_byte`].
//!
//! The reply is bare data, like the matrix: the vendor concatenates whole
//! 64-byte replies without stripping anything (`1339-1344`), so a page whose
//! byte 0 is the opcode is an echo, and [`FnPage::echoed`] says so instead of
//! letting the echo land in the layer image.
//!
//! # Measured on the HE65 V2
//!
//! `0x90` does answer this board — the "it only echoes" note in the older probe
//! plan came from frames whose byte-7 checksum was left at zero, and those come
//! back as the request. Sealed, `90 00 00 FF 00 00 00 70` (os `win`, profile 0,
//! sentinel `0xFF`, page 0) returns the first 64 bytes of the Fn layer and the
//! pages 1..5 follow; pages 6 and 7 read all zero. Measured page 0 starts
//! `00 00 00 00 0A 02 00 00 …`, which is the app's `defaultFnMatrix` prefix
//! (`[0,0,0,0,10,2,…]`, `he65v2_class.pretty.js:9`), so the reply is the layer
//! and not an echo.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::frame::{Report, REPORT_LEN};
use crate::opcodes::{Family, Os};
use crate::read::{build, Framing};

/// Pages of a Fn layer read: `for (let n = 0; n < 8; n++)`
/// (`base_1ce4de03.pretty.js:1340`, `ycbase_f756a515.pretty.js:306`).
pub const FN_PAGES: u8 = 8;
/// One Fn layer is 128 slots of 4 bytes, the same size as a base layer.
pub const FN_BYTES: usize = REPORT_LEN * FN_PAGES as usize;

/// One `0x90` request, in the shape `family` actually sends.
///
/// `os` is ignored for yc500, whose frame has no OS byte — that is the vendor's
/// shape, not an omission here.
pub fn encode_fn_page(
    family: Family,
    profile: u8,
    os: Os,
    page: u8,
    framing: Framing,
) -> Result<Report, Error> {
    if page >= FN_PAGES {
        return Err(Error::Range {
            what: "fn page",
            value: page as u16,
            max: (FN_PAGES - 1) as u16,
        });
    }
    let fields: &[u8] = match family {
        Family::Gen2 => &[os.vendor_byte(), profile, 0xFF, page],
        Family::Yc500 => &[profile, page],
    };
    build(family.fn_get(), fields, framing)
}

/// All [`FN_PAGES`] requests for one Fn layer, page 0 first.
pub fn fn_read_frames(family: Family, profile: u8, os: Os) -> Result<[Report; FN_PAGES as usize], Error> {
    let mut frames = [[0u8; REPORT_LEN]; FN_PAGES as usize];
    for (page, slot) in frames.iter_mut().enumerate() {
        *slot = encode_fn_page(family, profile, os, page as u8, Framing::Classic)?;
    }
    Ok(frames)
}

/// One `0x90` reply page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FnPage {
    pub page: u8,
    /// All 64 bytes exactly as received; the vendor concatenates them whole.
    pub bytes: [u8; REPORT_LEN],
    /// Byte 0 is the opcode, i.e. the board echoed the request instead of
    /// answering it.
    pub echoed: bool,
}

impl FnPage {
    /// Decode one page; `family` picks the opcode an echo would carry.
    pub fn decode(family: Family, page: u8, reply: &[u8]) -> Result<Self, Error> {
        if page >= FN_PAGES {
            return Err(Error::Range {
                what: "fn page",
                value: page as u16,
                max: (FN_PAGES - 1) as u16,
            });
        }
        if reply.len() < REPORT_LEN {
            return Err(Error::ReportLength(reply.len()));
        }
        let mut bytes = [0u8; REPORT_LEN];
        bytes.copy_from_slice(&reply[..REPORT_LEN]);
        Ok(Self {
            page,
            echoed: bytes[0] == family.fn_get(),
            bytes,
        })
    }
}

/// Join eight pages into the 512-byte Fn layer, refusing an incomplete set.
///
/// An echoing page is *not* refused here — the caller decides, because a board
/// that answers `0x90` with its own request is telling us it has no Fn layer to
/// read, and that is information, not corruption. [`FnLayer::answered`] is the
/// question to ask.
pub fn join_fn_pages(pages: &[FnPage]) -> Result<Vec<u8>, Error> {
    if pages.len() != FN_PAGES as usize {
        return Err(Error::Range {
            what: "fn pages supplied",
            value: pages.len() as u16,
            max: FN_PAGES as u16,
        });
    }
    let mut out = vec![0u8; FN_BYTES];
    for page in pages {
        let start = page.page as usize * REPORT_LEN;
        out[start..start + REPORT_LEN].copy_from_slice(&page.bytes);
    }
    Ok(out)
}

/// A whole Fn-layer read: the eight pages and the joined image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FnLayer {
    pub profile: u8,
    pub os: Os,
    pub image: Vec<u8>,
    /// Pages that came back as the request itself.
    pub echoed_pages: u8,
}

impl FnLayer {
    /// `true` when at least one page answered instead of echoing, i.e. the
    /// board actually has an Fn layer behind `0x90`.
    pub fn answered(&self) -> bool {
        self.echoed_pages < FN_PAGES
    }

    pub fn decode(family: Family, profile: u8, os: Os, replies: &[&[u8]]) -> Result<Self, Error> {
        if replies.len() != FN_PAGES as usize {
            return Err(Error::Range {
                what: "fn replies",
                value: replies.len() as u16,
                max: FN_PAGES as u16,
            });
        }
        let mut pages = Vec::with_capacity(FN_PAGES as usize);
        for (page, reply) in replies.iter().enumerate() {
            pages.push(FnPage::decode(family, page as u8, reply)?);
        }
        let echoed_pages = pages.iter().filter(|p| p.echoed).count() as u8;
        Ok(Self {
            profile,
            os,
            image: join_fn_pages(&pages)?,
            echoed_pages,
        })
    }

}

/// The opcode a Fn-layer read uses, in both families.
pub const FN_OPCODE: u8 = 0x90;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_measured_he65v2_request_is_what_this_module_builds() {
        // 90 00 00 FF 00 00 00 70 — os win, profile 0, sentinel, page 0.
        let frame = encode_fn_page(Family::Gen2, 0, Os::Win, 0, Framing::Classic).unwrap();
        assert_eq!(&frame[..8], &[0x90, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x70]);
        assert!(frame[8..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn the_measured_answer_is_the_layer_and_not_an_echo() {
        // Page 0 as the board returned it; the prefix is the app's defaultFnMatrix.
        let mut page = [0u8; REPORT_LEN];
        page[..8].copy_from_slice(&[0, 0, 0, 0, 0x0A, 0x02, 0, 0]);
        page[20] = 0x0A;
        page[21] = 0x18;
        let decoded = FnPage::decode(Family::Gen2, 0, &page).unwrap();
        assert!(!decoded.echoed, "byte 0 é 0x00, não o opcode");
        assert_eq!(&decoded.bytes[4..6], &[0x0A, 0x02]);
        // Pages 6 and 7 of this board are all zero, and still not echoes.
        let empty = [0u8; REPORT_LEN];
        assert!(!FnPage::decode(Family::Gen2, 6, &empty).unwrap().echoed);
        assert!(!FnPage::decode(Family::Gen2, 7, &empty).unwrap().echoed);
    }
}
