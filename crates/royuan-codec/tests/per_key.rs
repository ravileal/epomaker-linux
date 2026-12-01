//! Per-key RGB: byte-exact fixtures from the vendor bundle, paging boundaries,
//! round-trip through the reply shape, and the refusals.

use royuan_codec::per_key::{
    self, Block, LayerHeader, Layout, BLOCK_OFFSET, COLOUR_BYTES, FLASH_LAST, FLASH_PAGES,
    LAYER_BYTES, LAYER_KEYS, LAYER_LAST, LAYER_PAGES, LED_SLOTS, PAGE_BYTES, RECORD_BYTES,
    RECORD_LAST, RECORD_PAGES,
};
use royuan_codec::{checksum_bit7, Error, Family, Rgb};

fn block_with(entries: &[(usize, u8, u8, u8)]) -> Block {
    let mut block = Block::blank();
    for (slot, r, g, b) in entries {
        block.set_colour(*slot, Rgb::new(*r, *g, *b)).unwrap();
    }
    block
}

/// Build the reply pages a firmware would send for a 512-byte block: header
/// 0x55, opcode 0x14, content size, address, payload at byte 8.
fn read_replies(bytes: &[u8]) -> Vec<[u8; 64]> {
    let mut out = Vec::new();
    for page in per_key::paginate(bytes.len(), Some(bytes)).unwrap() {
        let mut reply = [0u8; 64];
        reply[0] = per_key::REPLY_HEADER;
        reply[1] = 0x14;
        reply[2] = page.len;
        reply[3] = page.addr as u8;
        reply[4] = (page.addr >> 8) as u8;
        reply[8..].copy_from_slice(&page.payload);
        out.push(reply);
    }
    out
}

#[test]
fn layer_geometry_is_126_keys_in_7_pages_of_56() {
    // `for (let e = 0; e < 126; e++)`, 3 bytes each, 7 pages, last carries 42.
    assert_eq!(LAYER_KEYS, 126);
    assert_eq!(LAYER_BYTES, 378);
    assert_eq!(LAYER_PAGES, 7);
    assert_eq!(LAYER_LAST, 42);
    let pages = per_key::layer_pages(&[0u8; LAYER_BYTES]).unwrap();
    assert_eq!(pages.len(), LAYER_PAGES);
    assert_eq!(pages[0].len, 56);
    assert_eq!(pages[6].len as usize, LAYER_LAST);
    assert_eq!(pages[6].page, 6);
    assert!(pages[6].last);
    assert_eq!(pages[6].payload.len(), PAGE_BYTES);
    assert!(matches!(
        per_key::layer_pages(&[0u8; 384]),
        Err(Error::Layout(_))
    ));
}

#[test]
fn layer_write_is_byte_exact_for_both_headers() {
    let mut colours = vec![0u8; LAYER_BYTES];
    colours[..3].copy_from_slice(&[0x11, 0x22, 0x33]);
    colours[3 * 125..3 * 125 + 3].copy_from_slice(&[0x44, 0x55, 0x66]);

    // v1: [0x0C, layer, 0xFF, page, 56, last, 0, ck] (38789-38823).
    let v1 = per_key::encode_layer_write(Family::Yc500, LayerHeader::V1, 2, &colours).unwrap();
    assert_eq!(v1.len(), LAYER_PAGES);
    assert_eq!(&v1[0][..7], &[0x0C, 0x02, 0xFF, 0x00, 0x38, 0x00, 0x00]);
    assert_eq!(v1[0][7], checksum_bit7(&v1[0]), "checksum em byte 7");
    assert_eq!(&v1[0][8..11], &[0x11, 0x22, 0x33]);
    assert_eq!(&v1[6][..7], &[0x0C, 0x02, 0xFF, 0x06, 0x38, 0x01, 0x00]);
    assert_eq!(&v1[6][8 + 39..8 + 42], &[0x44, 0x55, 0x66], "tecla 125");
    assert_eq!(v1[6][8 + 42], 0x00, "zero fill depois dos 42 bytes");
    assert_eq!(v1[6][7], checksum_bit7(&v1[6]));

    // v2: [0x0C, layer, 0x80, 0x01, page, 0, 0, ck], no last flag.
    let v2 = per_key::encode_layer_write(Family::Gen2, LayerHeader::V2, 2, &colours).unwrap();
    assert_eq!(&v2[0][..7], &[0x0C, 0x02, 0x80, 0x01, 0x00, 0x00, 0x00]);
    assert_eq!(&v2[6][..7], &[0x0C, 0x02, 0x80, 0x01, 0x06, 0x00, 0x00]);
    assert_eq!(v2[6][7], checksum_bit7(&v2[6]));

    // The checksum is the crate's Bit7 rule: 0xFF - sum(bytes 0..=6).
    let sum: u8 = v1[0][..7].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    assert_eq!(v1[0][7], 0xFFu8.wrapping_sub(sum));
}

#[test]
fn layer_read_requests_seven_pages_in_both_shapes() {
    let v1 = per_key::encode_layer_read(Family::Yc500, LayerHeader::V1, 3).unwrap();
    assert_eq!(v1.len(), LAYER_PAGES);
    for (page, frame) in v1.iter().enumerate() {
        assert_eq!(&frame[..7], &[0x8C, 0x03, 0xFF, page as u8, 0, 0, 0]);
        assert_eq!(frame[7], checksum_bit7(frame));
        assert!(frame[8..].iter().all(|byte| *byte == 0));
    }
    let v2 = per_key::encode_layer_read(Family::Gen2, LayerHeader::V2, 3).unwrap();
    assert_eq!(&v2[0][..7], &[0x8C, 0x03, 0x00, 0, 0, 0, 0]);
    assert_eq!(&v2[6][..7], &[0x8C, 0x03, 0x06, 0, 0, 0, 0]);
}

#[test]
fn layer_round_trips_and_validates_the_layout() {
    let mut colours = vec![0u8; LAYER_BYTES];
    for (key, byte) in colours.iter_mut().enumerate() {
        *byte = (key % 251) as u8;
    }
    let writes = per_key::encode_layer_write(Family::Yc500, LayerHeader::V1, 0, &colours).unwrap();
    // Echo the pages back the way the firmware would: header 0x55, same payload.
    let replies: Vec<[u8; 64]> = writes
        .iter()
        .map(|frame| {
            let mut reply = *frame;
            reply[0] = per_key::REPLY_HEADER;
            reply[1] = 0x8C;
            reply
        })
        .collect();
    assert_eq!(
        per_key::decode_layers(LayerHeader::V1, &replies).unwrap(),
        colours
    );

    // Key-addressed write through a layout: key 0 owns slot 5.
    let layout = Layout::new(&[5, 0]).unwrap();
    let frames = per_key::encode_layer_keys(
        Family::Yc500,
        LayerHeader::V1,
        1,
        &layout,
        &[Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)],
    )
    .unwrap();
    assert_eq!(&frames[0][8 + 15..8 + 18], &[1, 2, 3]);
    assert_eq!(&frames[0][8..8 + 3], &[4, 5, 6]);

    // A layout with more keys than the layer holds is refused.
    let too_many = Layout::new(&(0..127u8).collect::<Vec<u8>>()).unwrap();
    assert!(matches!(
        per_key::encode_layer_keys(
            Family::Yc500,
            LayerHeader::V1,
            0,
            &too_many,
            &vec![Rgb::new(0, 0, 0); 127]
        ),
        Err(Error::Range { .. })
    ));
    // A colour count that disagrees with the layout is refused.
    assert!(matches!(
        per_key::encode_layer_keys(
            Family::Yc500,
            LayerHeader::V1,
            0,
            &layout,
            &[Rgb::new(0, 0, 0); 3]
        ),
        Err(Error::Layout(_))
    ));
    // Seven replies are required; six is a short read, not a guess.
    assert!(matches!(
        per_key::decode_layers(LayerHeader::V1, &replies[..6]),
        Err(Error::Layout(_))
    ));
}

#[test]
fn page_geometry_matches_the_vendor_pager() {
    // 512-byte block at 56 per page = 10 pages, last carries 8 (`SF` 101274/101277).
    assert_eq!(RECORD_PAGES, 10);
    assert_eq!(RECORD_LAST, 8);
    let pages = per_key::paginate(RECORD_BYTES, None).unwrap();
    assert_eq!(pages.len(), RECORD_PAGES);
    assert_eq!(pages[0].addr, 0);
    assert_eq!(pages[1].addr, 56);
    assert_eq!(pages[9].addr, 504);
    assert_eq!(pages[9].len as usize, RECORD_LAST);
    assert!(pages[9].last);
    assert!(pages[..9].iter().all(|page| !page.last));

    // 384-byte packed block at 56 per page = 7 pages, last carries 48.
    assert_eq!(FLASH_PAGES, 7);
    assert_eq!(FLASH_LAST, 48);
    let flash = per_key::paginate(COLOUR_BYTES, None).unwrap();
    assert_eq!(flash.len(), FLASH_PAGES);
    assert_eq!(flash[6].addr, 336);
    assert_eq!(flash[6].len as usize, FLASH_LAST);
    assert!(flash[6].last);
}

#[test]
fn write_page_is_byte_exact_from_the_vendor_frame_builder() {
    // `SF` (bundle.pretty.js:101314-101319): 0xAA, op, contentSize, addrLo,
    // addrHi, extra, last, 0, payload at 8.
    let block = block_with(&[(0, 0x11, 0x22, 0x33), (1, 0x44, 0x55, 0x66)]);
    let frames = per_key::encode_block_write(Family::Yc500, &block).unwrap();
    assert_eq!(frames.len(), RECORD_PAGES);

    let first = frames[0];
    assert_eq!(
        &first[..8],
        &[0xAA, 0x24, 56, 0x00, 0x00, 0x00, 0x00, 0x00],
        "cabeçalho da página 0"
    );
    assert_eq!(
        &first[BLOCK_OFFSET..BLOCK_OFFSET + 8],
        &[0x00, 0x11, 0x22, 0x33, 0x01, 0x44, 0x55, 0x66],
        "dois primeiros registros [id, r, g, b]"
    );
    // Records 2..13 are blank: id == slot, colour 0.
    assert_eq!(&first[BLOCK_OFFSET + 8..BLOCK_OFFSET + 12], &[0x02, 0, 0, 0]);

    // Last page: 8 bytes, commit flag in byte 6, address 504 little-endian.
    let last = frames[9];
    assert_eq!(&last[..8], &[0xAA, 0x24, 8, 0xF8, 0x01, 0x00, 0x01, 0x00]);
    assert_eq!(last[BLOCK_OFFSET], 0x7E); // record 126, id 126
    assert_eq!(last[BLOCK_OFFSET + 4], 0x7F); // record 127, id 127
    assert!(last[8 + 8..].iter().all(|byte| *byte == 0), "zero fill");

    // The write opcode is 0x24 in both families and the frame has no checksum.
    assert_eq!(frames[0][1], Family::Gen2.custom_led_set());
}

#[test]
fn reads_request_every_page_and_live_read_carries_index_markers() {
    let stored = per_key::encode_block_read(Family::Yc500).unwrap();
    assert_eq!(stored.len(), RECORD_PAGES);
    assert_eq!(stored[0][1], 0x14);
    assert_eq!(stored[0][2], 56);
    assert_eq!(stored[9][2], 8);
    assert!(stored[0][BLOCK_OFFSET..].iter().all(|byte| *byte == 0));

    // GET_ALL_LIGHTS_RGB: 512 bytes of [id, 0, 0, 0] markers (101907-101916).
    let live = per_key::encode_live_read(Family::Yc500).unwrap();
    assert_eq!(live.len(), RECORD_PAGES);
    assert_eq!(live[0][1], 0x33);
    assert_eq!(&live[0][BLOCK_OFFSET..BLOCK_OFFSET + 8], &[0, 0, 0, 0, 1, 0, 0, 0]);
    // Markers continue across the page boundary: page 1 starts at LED 14.
    assert_eq!(&live[1][BLOCK_OFFSET..BLOCK_OFFSET + 4], &[14, 0, 0, 0]);

    // CLEAR_LED_DATA is a bare frame (102255-102262); content size stays at the
    // sender default 24 and the last-packet flag is set.
    let clear = per_key::encode_clear(Family::Gen2);
    assert_eq!(&clear[..8], &[0xAA, 0x36, 24, 0, 0, 0, 1, 0]);
    assert!(clear[8..].iter().all(|byte| *byte == 0));
}

#[test]
fn block_round_trips_through_the_reply_shape() {
    let block = block_with(&[(0, 1, 2, 3), (17, 200, 100, 50), (127, 9, 8, 7)]);
    let requests = per_key::encode_block_write(Family::Gen2, &block).unwrap();
    assert_eq!(requests.len(), RECORD_PAGES);
    // The firmware stored the block; reading it back answers with 0x14 pages.
    let replies = read_replies(&block.to_bytes());
    let decoded = per_key::decode_block(Family::Gen2, &replies).unwrap();
    assert_eq!(decoded, block);
    assert_eq!(decoded.colour(17).unwrap(), Rgb::new(200, 100, 50));
    assert_eq!(decoded.colour(127).unwrap(), Rgb::new(9, 8, 7));
    assert_eq!(decoded.id(127).unwrap(), 127);

    // Same bytes via the 384-byte colour view.
    let colours = block.to_colours();
    assert_eq!(colours.len(), COLOUR_BYTES);
    assert_eq!(Block::from_colours(&colours).unwrap(), block);
}

#[test]
fn pages_must_cover_the_whole_block() {
    let block = Block::blank();
    let mut replies = read_replies(&block.to_bytes());
    // Drop the page that carries bytes 112..168: joining must refuse, not
    // return a short block.
    replies.remove(2);
    match per_key::decode_block(Family::Yc500, &replies) {
        Err(Error::Layout(reason)) => assert!(reason.contains("incompleta"), "{reason}"),
        other => panic!("esperava recusa por lacuna, veio {other:?}"),
    }

    // A page whose header is not the expected opcode is refused.
    let mut wrong = replies[0];
    wrong[1] = 0x99;
    assert!(matches!(
        per_key::decode_page(&wrong, 0x24),
        Err(Error::Opcode { .. })
    ));
}

#[test]
fn index_and_layout_refusals() {
    // 128 is the last slot; 128 itself is out.
    let block = Block::blank();
    assert!(block.colour(LED_SLOTS).is_err());
    assert!(block.colour(u16::MAX as usize).is_err());
    let mut block = block;
    assert!(matches!(
        block.set_colour(LED_SLOTS, Rgb::new(1, 2, 3)),
        Err(Error::Range { .. })
    ));

    // A board layout longer than the wire index space, with a duplicate, or
    // with an id past 127 is refused.
    let too_many: Vec<u8> = (0..=128u8).collect();
    assert!(matches!(Layout::new(&too_many), Err(Error::Range { .. })));
    assert!(matches!(Layout::new(&[0, 0]), Err(Error::Layout(_))));
    assert!(matches!(Layout::new(&[0, 200]), Err(Error::Range { .. })));
    assert!(matches!(Layout::new(&[]), Err(Error::Layout(_))));

    // Key-addressed access is bounds-checked against the layout, never clamped.
    let layout = Layout::new(&[0, 1, 2]).unwrap();
    assert_eq!(layout.key_count(), 3);
    assert_eq!(layout.wire_id(2).unwrap(), 2);
    assert_eq!(layout.colour_offset(2).unwrap(), 6);
    assert_eq!(layout.record_offset(2).unwrap(), 8);
    assert!(matches!(layout.wire_id(3), Err(Error::Range { .. })));

    // Colour count must match the layout.
    assert!(matches!(
        per_key::encode_keys_write(Family::Yc500, &layout, &[Rgb::new(0, 0, 0); 4]),
        Err(Error::Layout(_))
    ));
    let ok = per_key::encode_keys_write(
        Family::Yc500,
        &layout,
        &[Rgb::new(1, 1, 1), Rgb::new(2, 2, 2), Rgb::new(3, 3, 3)],
    )
    .unwrap();
    assert_eq!(ok[0][BLOCK_OFFSET..BLOCK_OFFSET + 4], [0, 1, 1, 1]);
    assert_eq!(ok[0][BLOCK_OFFSET + 4..BLOCK_OFFSET + 8], [1, 2, 2, 2]);
}

#[test]
fn non_identity_layout_places_colour_on_the_right_record() {
    // Key 0 owns wire slot 5, key 1 owns slot 4 (a mirrored row, for instance).
    let layout = Layout::new(&[5, 4]).unwrap();
    let frames =
        per_key::encode_keys_write(Family::Gen2, &layout, &[Rgb::new(0xAA, 0, 0), Rgb::new(0, 0xBB, 0)])
            .unwrap();
    let page = frames[0];
    assert_eq!(page[BLOCK_OFFSET + 4 * 4], 4, "id do slot 4");
    assert_eq!(&page[BLOCK_OFFSET + 4 * 4 + 1..BLOCK_OFFSET + 4 * 4 + 4], &[0, 0xBB, 0]);
    assert_eq!(page[BLOCK_OFFSET + 5 * 4], 5, "id do slot 5");
    assert_eq!(&page[BLOCK_OFFSET + 5 * 4 + 1..BLOCK_OFFSET + 5 * 4 + 4], &[0xAA, 0, 0]);

    let mut block = Block::blank();
    block.set_key_colour(&layout, 0, Rgb::new(0xAA, 0, 0)).unwrap();
    assert_eq!(block.colour_of_key(&layout, 0).unwrap(), Rgb::new(0xAA, 0, 0));
}

#[test]
fn flash_pager_and_led_data_header() {
    let colours: Vec<u8> = (0..COLOUR_BYTES).map(|index| index as u8).collect();
    let pages = per_key::encode_flash_pages(Family::Yc500, &colours).unwrap();
    assert_eq!(pages.len(), FLASH_PAGES);
    assert_eq!(&pages[0][..8], &[0xAA, 0x32, 56, 0x00, 0x00, 0x00, 0x00, 0x00]);
    assert_eq!(&pages[6][..8], &[0xAA, 0x32, 48, 0x50, 0x01, 0x00, 0x01, 0x00]);
    assert_eq!(pages[6][BLOCK_OFFSET], 336u16 as u8);

    let replies: Vec<[u8; 64]> = pages.iter().map(|page| *page).collect();
    let mut echoed: Vec<[u8; 64]> = Vec::new();
    for page in &replies {
        let mut reply = *page;
        reply[0] = per_key::REPLY_HEADER;
        echoed.push(reply);
    }
    assert_eq!(
        per_key::decode_flash_pages(Family::Yc500, &echoed).unwrap(),
        colours
    );

    // SET_LED_DATA pages: [0xAA, 0x42, pageHi, pageLo, totalHi, totalLo]
    // (bundle.pretty.js:102337-102343). The vendor total is len/56 + 1 = 7.
    let data = per_key::encode_led_data_pages(Family::Yc500, &colours).unwrap();
    assert_eq!(data.len(), FLASH_PAGES);
    assert_eq!(&data[0][..6], &[0xAA, 0x42, 0x00, 0x00, 0x00, 0x07]);
    assert_eq!(&data[6][..6], &[0xAA, 0x42, 0x00, 0x06, 0x00, 0x07]);
}

#[test]
fn wireless_variants_are_reads_in_rgb565() {
    // 0x3B takes the id list and answers in the same order, payload at byte 8,
    // battery at byte 5 (`101974-102017`).
    let ids = [7u8, 1u8];
    let request = per_key::encode_24g_64(Family::Gen2, &ids).unwrap();
    assert_eq!(&request[..3], &[0xAA, 0x3B, 4]);

    let mut reply = [0u8; 64];
    reply[0] = per_key::REPLY_HEADER;
    reply[1] = 0x3B;
    reply[5] = 88;
    reply[BLOCK_OFFSET] = 0xF8; // 11111 000000 00000 -> pure red
    reply[BLOCK_OFFSET + 1] = 0x00;
    reply[BLOCK_OFFSET + 2] = 0x03; // 00000 000111 00000 -> green 7 -> 28
    reply[BLOCK_OFFSET + 3] = 0x80;
    let (colours, battery) = per_key::decode_24g_64(Family::Gen2, &reply, &ids).unwrap();
    assert_eq!(battery, 88);
    assert_eq!(colours[0], (7, Rgb::new(248, 0, 0)));
    assert_eq!(colours[1], (1, Rgb::new(0, 112, 0)));

    // 0x37 pages by index and reads the body from byte 4.
    let mut page = [0u8; 64];
    page[0] = per_key::REPLY_HEADER;
    page[1] = 0x37;
    page[3] = 42;
    page[4] = 0x00;
    page[5] = 0x1F; // 00000 000000 11111 -> blue 248
    let (colours, battery) = per_key::decode_24g_page(Family::Yc500, &page, 1).unwrap();
    assert_eq!(battery, 42);
    assert_eq!(colours[0], Rgb::new(0, 0, 248));
    assert_eq!(per_key::rgb565(0xF800), Rgb::new(248, 0, 0));
}

#[test]
fn page_builder_refuses_oversized_and_short_payloads() {
    assert!(matches!(per_key::paginate(0, None), Err(Error::Payload(0))));
    assert!(matches!(
        per_key::paginate(RECORD_BYTES, Some(&[0; 8])),
        Err(Error::Payload(8))
    ));
    let page = per_key::LedPage {
        index: 0,
        addr: 0,
        len: 56,
        payload: vec![0; PAGE_BYTES],
        last: false,
    };
    assert!(per_key::encode_page(0x24, &page).is_ok());
    let short = per_key::LedPage {
        payload: vec![0; 8],
        ..page
    };
    assert!(matches!(per_key::encode_page(0x24, &short), Err(Error::Payload(8))));
    assert!(matches!(
        per_key::encode_flash_pages(Family::Yc500, &[0; 8]),
        Err(Error::Payload(8))
    ));
}
