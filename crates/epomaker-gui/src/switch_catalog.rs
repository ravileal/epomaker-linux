//! The supplier's switch catalogue: the 20 `shaftTypes` production codes the
//! vendor app names, plus every entry of the vendor's own switch-type library.
//!
//! Sources, transcribed without renaming anything:
//!
//! * `re/vendor/index-DOA6YhL7.js:3` — the English `settings.shaftTypes` block
//!   (the same block repeated in `bundle.pretty.js:4223`), and
//!   `re/vendor/index-DOA6YhL7.js:10` — its Chinese twin. These carry the 20
//!   production codes (`rlwCy1`, `type2`, …).
//! * `re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:40` — the
//!   vendor driver's `switchType` enum (`Fk`), 136 members keyed by the Chinese
//!   name the model records publish, each with its numeric switch-type id.
//! * `re/vendor/app_v4/resources/app/dist/js/5789724e.js` — the English locale
//!   dictionary for those names. Where it has no entry the Chinese name is
//!   shown unchanged: nothing is translated by hand.
//!
//! A manufacturer is recorded only where the published name literally says one
//! (`Outemu`, `GaoTe`, `Haimu`, `Kaihua`, `TTC`, `Cherry`, `WOMIER`,
//! `EPOMAKER`, `OWlab`). Everything else is grouped under
//! "sem fabricante declarado"; Chinese-only names stay unattributed rather
//! than guessed.

use rust_i18n::t;

/// One switch the supplier names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogSwitch {
    /// Supplier production code (`rlwCy1`, `type2`, …); library entries use
    /// `switchType<id>` from the vendor enum's numeric value.
    pub key: &'static str,
    /// Display name from the vendor dictionary: English when the locale
    /// publishes one, otherwise the Chinese name exactly as published.
    pub name_en: &'static str,
    /// Chinese name the model records publish, when the vendor publishes one.
    pub name_cn: Option<&'static str>,
    /// Manufacturer, only where the published name literally says one.
    pub manufacturer: Option<&'static str>,
    /// `arquivo:linha` of the vendor data this entry comes from.
    pub source: &'static str,
}

/// Origin of the 20 `shaftTypes` codes: English block and Chinese twin.
pub const SHAFT_SOURCE: &str = "re/vendor/index-DOA6YhL7.js:3 (en) / :10 (zh)";

/// Origin of the 136-entry switch-type library.
pub const LIBRARY_SOURCE: &str =
    "re/vendor/app_v4/resources/app/dist/js/index.e985458e.js:40";

/// One `shaftTypes` production-code entry.
const fn shaft(
    key: &'static str,
    name_en: &'static str,
    name_cn: Option<&'static str>,
    manufacturer: Option<&'static str>,
) -> CatalogSwitch {
    CatalogSwitch {
        key,
        name_en,
        name_cn,
        manufacturer,
        source: SHAFT_SOURCE,
    }
}

/// One member of the vendor's switch-type library.
const fn library(
    key: &'static str,
    name_en: &'static str,
    name_cn: &'static str,
    manufacturer: Option<&'static str>,
) -> CatalogSwitch {
    CatalogSwitch {
        key,
        name_en,
        name_cn: Some(name_cn),
        manufacturer,
        source: LIBRARY_SOURCE,
    }
}

/// How many members the vendor's switch-type enum has: the bundle figure the
/// tests hold the catalogue to.
pub const VENDOR_LIBRARY_ENTRIES: usize = 136;

/// The 20 `shaftTypes` codes followed by the 126 library members they do not
/// already name: 146 entries, 136 distinct Chinese names.
pub const SWITCHES: [CatalogSwitch; 146] = [
    shaft(
        "epomakerCreamyJadeMagnetic",
        "EPOMAKER Creamy Jade Magnetic",
        None,
        Some("EPOMAKER"),
    ),
    shaft(
        "rlwCy1",
        "Magnetic Jade",
        Some("磁玉"),
        Some("RLW"),
    ),
    shaft(
        "rlwCy1Switch",
        "Magnetic Jade Switch",
        None,
        Some("RLW"),
    ),
    shaft(
        "rlwTc1",
        "Magneto King Switch",
        None,
        Some("RLW"),
    ),
    shaft(
        "rlwHmb",
        "Haimu Ice Jade Switch",
        Some("冰玉"),
        Some("Haimu"),
    ),
    shaft(
        "rlwCyg",
        "Magnetic Jade Gaming",
        Some("磁玉gaming"),
        Some("RLW"),
    ),
    shaft(
        "rlwGw1",
        "Porcelain White",
        Some("磁白轴"),
        Some("RLW"),
    ),
    shaft(
        "rlwMl2",
        "ML2",
        None,
        Some("RLW"),
    ),
    shaft(
        "yunyu",
        "Yunyu Magnetic",
        Some("云玉磁轴"),
        None,
    ),
    shaft(
        "taishan",
        "Taishan",
        Some("泰山轴"),
        None,
    ),
    shaft(
        "jadePro",
        "Jade Pro",
        Some("磁玉pro"),
        None,
    ),
    shaft(
        "wanci",
        "Wanci King",
        Some("万磁王"),
        None,
    ),
    shaft(
        "type0",
        "Outemu",
        None,
        Some("Outemu"),
    ),
    shaft(
        "type1",
        "Magnetic Jade",
        Some("磁玉"),
        None,
    ),
    shaft(
        "type2",
        "Magnetic Jade Pro",
        Some("磁玉pro"),
        None,
    ),
    shaft(
        "type3",
        "Magnetic Jade Gaming",
        Some("磁玉gaming"),
        None,
    ),
    shaft(
        "type4",
        "Heavenly King",
        Some("天王"),
        None,
    ),
    shaft(
        "type5",
        "Magneto",
        None,
        None,
    ),
    shaft(
        "type6",
        "Outemu Silent",
        Some("高特静音磁轴"),
        Some("Outemu"),
    ),
    shaft(
        "type7",
        "Ice Jade",
        Some("冰玉"),
        None,
    ),
    library(
        "switchType0",
        "Outemu",
        "高特",
        Some("Outemu"),
    ),
    library(
        "switchType6",
        "Cotai",
        "科泰",
        None,
    ),
    library(
        "switchType7",
        "Mechanical Switch",
        "机械轴",
        None,
    ),
    library(
        "switchType9",
        "Magnetic Jade Customized",
        "磁玉定制",
        None,
    ),
    library(
        "switchType10",
        "Magneto PRO",
        "万磁王pro",
        None,
    ),
    library(
        "switchType11",
        "Heavenly King SE",
        "天王SE",
        None,
    ),
    library(
        "switchType12",
        "Magneto RGB",
        "万磁王RGB",
        None,
    ),
    library(
        "switchType13",
        "Magneto POM",
        "万磁王POM",
        None,
    ),
    library(
        "switchType14",
        "Magneto God",
        "磁神轴",
        None,
    ),
    library(
        "switchType15",
        "Kaihua Switch",
        "凯华轴",
        Some("Kaihua"),
    ),
    library(
        "switchType16",
        "TTC Magnet King",
        "TTC万磁王",
        Some("TTC"),
    ),
    library(
        "switchType17",
        "Crystal White",
        "幻晶白",
        None,
    ),
    library(
        "switchType18",
        "Orange Magnet",
        "磁橙",
        None,
    ),
    library(
        "switchType19",
        "Newcomer",
        "新秀",
        None,
    ),
    library(
        "switchType20",
        "Soldier King",
        "兵王",
        None,
    ),
    library(
        "switchType21",
        "Aquarius",
        "水瓶座",
        None,
    ),
    library(
        "switchType22",
        "Magnetic Powder",
        "磁粉",
        None,
    ),
    library(
        "switchType23",
        "Ice Mint",
        "冰薄荷",
        None,
    ),
    library(
        "switchType24",
        "Star Attraction",
        "星引力",
        None,
    ),
    library(
        "switchType25",
        "Shine",
        "炫光",
        None,
    ),
    library(
        "switchType26",
        "桃晶",
        "桃晶",
        None,
    ),
    library(
        "switchType27",
        "Blue Jade",
        "青玉",
        None,
    ),
    library(
        "switchType28",
        "Magnetic Pole",
        "磁极",
        None,
    ),
    library(
        "switchType29",
        "Cherry魔晶磁轴",
        "Cherry魔晶磁轴",
        Some("Cherry"),
    ),
    library(
        "switchType30",
        "紫晶",
        "紫晶",
        None,
    ),
    library(
        "switchType31",
        "Lightning",
        "闪电",
        None,
    ),
    library(
        "switchType32",
        "Crystal Blue",
        "幻晶蓝",
        None,
    ),
    library(
        "switchType34",
        "Hejin",
        "禾金",
        None,
    ),
    library(
        "switchType35",
        "矮磁玉",
        "矮磁玉",
        None,
    ),
    library(
        "switchType36",
        "Magnetic Rice",
        "磁稻",
        None,
    ),
    library(
        "switchType37",
        "Haimu Arctic Switch",
        "海木北极轴",
        Some("Haimu"),
    ),
    library(
        "switchType38",
        "Qinghua",
        "青花",
        None,
    ),
    library(
        "switchType39",
        "GaoTe Blue Ice Switch",
        "高特蓝冰轴",
        Some("Outemu"),
    ),
    library(
        "switchType40",
        "White Jade Magnet",
        "白玉磁轴",
        None,
    ),
    library(
        "switchType41",
        "高特风暴轴",
        "高特风暴轴",
        None,
    ),
    library(
        "switchType42",
        "高特暮蝶轴",
        "高特暮蝶轴",
        None,
    ),
    library(
        "switchType43",
        "灭霸轴",
        "灭霸轴",
        None,
    ),
    library(
        "switchType44",
        "精灵王轴",
        "精灵王轴",
        None,
    ),
    library(
        "switchType45",
        "Kaihua D30D32",
        "凯华D30D32",
        Some("Kaihua"),
    ),
    library(
        "switchType46",
        "Red Sky Axis",
        "赤霄轴",
        None,
    ),
    library(
        "switchType47",
        "Xuanwu Axis",
        "玄武轴",
        None,
    ),
    library(
        "switchType48",
        "ZaoDi Axis",
        "造迪轴",
        None,
    ),
    library(
        "switchType50",
        "Extreme magnetic pro",
        "极磁轴PRO",
        None,
    ),
    library(
        "switchType51",
        "Longhua Magnetism",
        "龙华轴",
        None,
    ),
    library(
        "switchType52",
        "FL轴",
        "FL轴",
        None,
    ),
    library(
        "switchType53",
        "Ruyi Axis",
        "如意轴",
        None,
    ),
    library(
        "switchType54",
        "凯华粉轴",
        "凯华粉轴",
        None,
    ),
    library(
        "switchType55",
        "Tian Qing Switch",
        "天青轴",
        None,
    ),
    library(
        "switchType56",
        "Pegasus Magnetic Axis",
        "天马磁轴",
        None,
    ),
    library(
        "switchType57",
        "Phoenix Silent Magnetic Axis",
        "凤凰静音磁轴",
        None,
    ),
    library(
        "switchType58",
        "RGB Magnetism",
        "极磁轴RGB",
        None,
    ),
    library(
        "switchType59",
        "Omega Magnetism",
        "欧米伽磁轴",
        None,
    ),
    library(
        "switchType60",
        "KB009E Switch",
        "KB009E轴",
        None,
    ),
    library(
        "switchType61",
        "Barbie Axis",
        "芭比轴",
        None,
    ),
    library(
        "switchType62",
        "Tianba Axis",
        "天霸轴",
        None,
    ),
    library(
        "switchType64",
        "Magnetic Jade Max",
        "磁玉Max",
        None,
    ),
    library(
        "switchType65",
        "Star Magnetic Shaft",
        "星磁轴",
        None,
    ),
    library(
        "switchType66",
        "玄爪轴",
        "玄爪轴",
        None,
    ),
    library(
        "switchType67",
        "风吟轴",
        "风吟轴",
        None,
    ),
    library(
        "switchType68",
        "紫焰磁轴",
        "紫焰磁轴",
        None,
    ),
    library(
        "switchType69",
        "Void Switch",
        "玄磁轴",
        None,
    ),
    library(
        "switchType70",
        "Liyu Magnetism",
        "璃玉轴",
        None,
    ),
    library(
        "switchType78",
        "璞玉轴",
        "璞玉轴",
        None,
    ),
    library(
        "switchType73",
        "海蓝轴",
        "海蓝轴",
        None,
    ),
    library(
        "switchType77",
        "冰玉磁轴",
        "冰玉磁轴",
        None,
    ),
    library(
        "switchType79",
        "Ice Jade Pro",
        "冰玉Pro",
        None,
    ),
    library(
        "switchType80",
        "Ice Cream Switch",
        "冰淇淋轴",
        None,
    ),
    library(
        "switchType81",
        "Purple Magnetic Switch",
        "磁紫轴",
        None,
    ),
    library(
        "switchType83",
        "Purple Nine Scepter",
        "九紫如意",
        None,
    ),
    library(
        "switchType84",
        "God's Eye Switch",
        "神启轴",
        None,
    ),
    library(
        "switchType87",
        "8.0 Magnetic Crystal Switch",
        "磁轴80",
        None,
    ),
    library(
        "switchType88",
        "EPOMAKER Linear Magnetic Axis",
        "EPOMAKER线性磁轴",
        Some("EPOMAKER"),
    ),
    library(
        "switchType89",
        "Electromagnetic Switch",
        "电磁轴",
        None,
    ),
    library(
        "switchType90",
        "WOMIER Switch",
        "WOMIER轴",
        Some("WOMIER"),
    ),
    library(
        "switchType91",
        "Mochi Magnetic Switch",
        "糯米糍磁轴",
        None,
    ),
    library(
        "switchType92",
        "White Star",
        "白星",
        None,
    ),
    library(
        "switchType113",
        "Purple Blade Switch",
        "紫刃磁轴",
        None,
    ),
    library(
        "switchType94",
        "Jellyfish Magnetic Switch",
        "水母磁轴",
        None,
    ),
    library(
        "switchType95",
        "星芒磁轴",
        "星芒磁轴",
        None,
    ),
    library(
        "switchType96",
        "紫云轴",
        "紫云轴",
        None,
    ),
    library(
        "switchType97",
        "粉泰山轴",
        "粉泰山轴",
        None,
    ),
    library(
        "switchType98",
        "Light Green",
        "极光绿",
        None,
    ),
    library(
        "switchType99",
        "Night Blue",
        "磁夜轴",
        None,
    ),
    library(
        "switchType100",
        "Gute Touch Bottom Magnetic Switch",
        "高特触底磁轴",
        None,
    ),
    library(
        "switchType102",
        "Light Green",
        "极光轴",
        None,
    ),
    library(
        "switchType105",
        "Ice Silent V2 Magnetic Switch",
        "冰静V2磁轴",
        None,
    ),
    library(
        "switchType106",
        "Silent Switch",
        "静谧轴",
        None,
    ),
    library(
        "switchType107",
        "Cloud Cyan Switch",
        "云青轴",
        None,
    ),
    library(
        "switchType108",
        "Click Spring Switch",
        "卡簧轴",
        None,
    ),
    library(
        "switchType109",
        "GaoTe Ice Jade",
        "高特冰玉",
        Some("Outemu"),
    ),
    library(
        "switchType110",
        "Water King Magnetic Shaft",
        "水王磁轴",
        None,
    ),
    library(
        "switchType114",
        "Qian Switch",
        "乾轴",
        None,
    ),
    library(
        "switchType115",
        "BMW Switch",
        "宝马轴",
        None,
    ),
    library(
        "switchType116",
        "RX120-MX",
        "RX120MX",
        None,
    ),
    library(
        "switchType117",
        "Eight Treasures Axis",
        "八宝轴",
        None,
    ),
    library(
        "switchType119",
        "Seawood Silent",
        "海木静音磁轴",
        None,
    ),
    library(
        "switchType120",
        "Peach Axis",
        "水蜜桃轴",
        None,
    ),
    library(
        "switchType121",
        "Cloud Magnet Axis",
        "云磁轴",
        None,
    ),
    library(
        "switchType122",
        "Tianba AIR Axis",
        "天霸AIR轴",
        None,
    ),
    library(
        "switchType123",
        "Blue Jade Magnetic Axis",
        "蓝玉磁轴",
        None,
    ),
    library(
        "switchType125",
        "Magnetic Crystal Switch",
        "磁晶轴",
        None,
    ),
    library(
        "switchType126",
        "UFO Purple",
        "UFO磁轴",
        None,
    ),
    library(
        "switchType127",
        "OWlab Ti",
        "OWlab_Ti",
        Some("OWlab"),
    ),
    library(
        "switchType128",
        "冰磁UltraR2",
        "冰磁UltraR2",
        None,
    ),
    library(
        "switchType129",
        "WS Flux",
        "八宝钻石磁轴",
        None,
    ),
    library(
        "switchType130",
        "Jade MAX",
        "佳达隆MAX",
        None,
    ),
    library(
        "switchType131",
        "Double Star Switch",
        "双星轴",
        None,
    ),
    library(
        "switchType132",
        "Tianqing Pro",
        "天青Pro",
        None,
    ),
    library(
        "switchType133",
        "Haimu Flounder Switch",
        "海木比目鱼轴",
        Some("Haimu"),
    ),
    library(
        "switchType134",
        "Magnetic Switch V2",
        "磁轴V2",
        None,
    ),
    library(
        "switchType135",
        "Crystal Field Magnetic Switch",
        "晶域磁轴",
        None,
    ),
    library(
        "switchType136",
        "Ice Isle Switch",
        "冰屿轴",
        None,
    ),
    library(
        "switchType137",
        "Ruixun Magnetic Amber Switch",
        "睿讯磁珀轴",
        None,
    ),
    library(
        "switchType138",
        "Black Magnetic Switch",
        "黑色磁轴",
        None,
    ),
    library(
        "switchType139",
        "Double Jade",
        "双玉",
        None,
    ),
    library(
        "switchType140",
        "High-Tech Red",
        "高特红",
        None,
    ),
    library(
        "switchType141",
        "Kingdom Axis Gaming",
        "天王轴电竞",
        None,
    ),
    library(
        "switchType145",
        "Xuhua",
        "旭华",
        None,
    ),
    library(
        "switchType146",
        "Wall Orange Switch",
        "围墙橙轴",
        None,
    ),
    library(
        "switchType148",
        "Moonlight Magnetic Switch V2",
        "月光磁轴V2",
        None,
    ),
    library(
        "switchType149",
        "Nova Magnetic Switch",
        "nova磁轴",
        None,
    ),
    library(
        "switchType150",
        "Moonlight Magnetic Switch Gram-force",
        "月光磁轴克重力",
        None,
    ),
    library(
        "switchType76",
        "Lime Switch",
        "青柠轴",
        None,
    ),
    library(
        "switchType152",
        "Meow Meow Magnetic Switch",
        "喵喵磁轴",
        None,
    ),
    library(
        "switchType154",
        "Xuhua Ice Shine",
        "旭华冰耀",
        None,
    ),
    library(
        "switchType157",
        "Freya",
        "芙蕾雅",
        None,
    ),
];

/// Group heading for entries whose maker the data does not name.
pub const NO_MANUFACTURER: &str = "sem fabricante declarado";

/// [`NO_MANUFACTURER`] in the current locale; the constant stays the
/// canonical group key [`grouped`] sorts by.
pub fn no_manufacturer_localized() -> String {
    t!("switch_catalog.no_manufacturer").into_owned()
}

impl CatalogSwitch {
    /// `true` when the search text matches the name, the code, the Chinese
    /// name or the manufacturer (case-insensitive).
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        self.name_en.to_lowercase().contains(&query)
            || self.key.to_lowercase().contains(&query)
            || self
                .name_cn
                .map(|name| name.to_lowercase().contains(&query))
                .unwrap_or(false)
            || self
                .manufacturer
                .map(|maker| maker.to_lowercase().contains(&query))
                .unwrap_or(false)
    }
}

/// Filter the catalogue by name, code, Chinese name or manufacturer.
pub fn search(query: &str) -> Vec<&'static CatalogSwitch> {
    SWITCHES.iter().filter(|entry| entry.matches(query)).collect()
}

/// The catalogue grouped by manufacturer, named groups sorted, the unnamed
/// group last. Two entries with the same English name stay separate: they are
/// different production codes (or different library ids).
pub fn grouped() -> Vec<(&'static str, Vec<&'static CatalogSwitch>)> {
    let mut groups: Vec<(&'static str, Vec<&'static CatalogSwitch>)> = Vec::new();
    for entry in SWITCHES.iter() {
        let maker = entry.manufacturer.unwrap_or(NO_MANUFACTURER);
        match groups.iter_mut().find(|(name, _)| *name == maker) {
            Some((_, list)) => list.push(entry),
            None => groups.push((maker, vec![entry])),
        }
    }
    groups.sort_by(|left, right| {
        let rank = |name: &str| if name == NO_MANUFACTURER { 1 } else { 0 };
        rank(left.0)
            .cmp(&rank(right.0))
            .then_with(|| left.0.cmp(right.0))
    });
    groups
}

/// Translate a Chinese `switchTypes` name into the supplier's display name,
/// but only for the pairs the vendor dictionary publishes.
pub fn catalog_name_for_cn(name: &str) -> Option<&'static str> {
    let name = name.trim();
    SWITCHES
        .iter()
        .find(|entry| entry.name_cn == Some(name))
        .map(|entry| entry.name_en)
}

/// The name to draw for a vendor Chinese name: the dictionary name when it is
/// not itself Chinese, else the catalogue key (`switchType12`) — an ASCII
/// handle the user can cross-reference. Empty only when the name is unknown to
/// the catalogue and no CJK face is installed; callers then draw their own
/// declaration.
pub fn drawable_name_for_cn(name: &str, fallback_font: bool) -> String {
    let english = catalog_name_for_cn(name).map(|english| crate::cjk::render(english, fallback_font));
    if let Some(english) = english {
        if !english.is_empty() {
            return english;
        }
    }
    SWITCHES
        .iter()
        .find(|entry| entry.name_cn == Some(name.trim()))
        .map(|entry| entry.key)
        .unwrap_or_default()
        .to_string()
}

/// One line of the supplier catalogue browser: display name, production code
/// and the Chinese name when a fallback face can draw it.
pub fn display_line(entry: &CatalogSwitch) -> String {
    display_line_with(entry, crate::cjk::available())
}

/// [`display_line`] with the fallback stated, so the test can ask for the
/// machine that has no CJK face.
pub fn display_line_with(entry: &CatalogSwitch, fallback_font: bool) -> String {
    let name = crate::cjk::render(entry.name_en, fallback_font);
    let name = if name.is_empty() {
        entry.key.to_string()
    } else {
        name
    };
    let customer = match entry.name_cn {
        Some(cn) if fallback_font && crate::cjk::has_cjk(cn) => format!("  ·  {cn}"),
        _ => String::new(),
    };
    format!("{name}  ·  {}{customer}", entry.key)
}

/// One line of "what the board declares": the record's own name, the catalogue
/// translation when there is one, and the origin. Drawn text, so the record's
/// Chinese goes through the sanitizer.
pub fn declared_line(row: &DeclaredSwitch) -> String {
    declared_line_with(row, crate::cjk::available())
}

/// [`declared_line`] with the fallback stated.
pub fn declared_line_with(row: &DeclaredSwitch, fallback_font: bool) -> String {
    let declared = crate::cjk::render(&row.declared, fallback_font);
    let declared = if declared.is_empty() {
        drawable_name_for_cn(&row.declared, fallback_font)
    } else {
        declared
    };
    let declared = if declared.is_empty() {
        t!("switch_catalog.declared.unnamed").into_owned()
    } else {
        declared
    };
    let name = row
        .catalog_name
        .map(|name| crate::cjk::render(name, fallback_font))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| t!("switch_catalog.declared.no_catalog_name").into_owned());
    let origin = if row.in_catalog {
        match row.manufacturer {
            Some(maker) => t!("switch_catalog.declared.catalog_origin", maker = maker).into_owned(),
            None => t!("switch_catalog.declared.catalog_no_maker").into_owned(),
        }
    } else {
        t!("switch_catalog.declared.outside_catalog").into_owned()
    };
    format!("{declared}  →  {name}  ·  {origin}")
}

/// One declared name, matched against the supplier catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredSwitch {
    /// The raw name from the model record.
    pub declared: String,
    /// Display name, when the vendor dictionary names this switch.
    pub catalog_name: Option<&'static str>,
    pub manufacturer: Option<&'static str>,
    /// `true` when the declared name is one of the catalogue entries.
    pub in_catalog: bool,
}

/// Compare the names the board declares with the supplier catalogue.
///
/// The result keeps the board's order and repeats nothing; a name with no
/// catalogue translation is listed as declared-only rather than dropped.
pub fn board_vs_catalog(declared: &[String]) -> Vec<DeclaredSwitch> {
    let mut rows: Vec<DeclaredSwitch> = Vec::new();
    for name in declared {
        if rows.iter().any(|row| &row.declared == name) {
            continue;
        }
        let catalog_name = catalog_name_for_cn(name);
        let entry = catalog_name.and_then(|english| {
            SWITCHES
                .iter()
                .find(|entry| entry.name_en.eq_ignore_ascii_case(english))
        });
        rows.push(DeclaredSwitch {
            declared: name.clone(),
            catalog_name,
            manufacturer: entry.and_then(|entry| entry.manufacturer),
            in_catalog: entry.is_some(),
        });
    }
    rows
}

/// How many catalogue entries name each manufacturer, for the group headers.
pub fn manufacturer_counts() -> Vec<(&'static str, usize)> {
    grouped()
        .into_iter()
        .map(|(name, list)| (name, list.len()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_catalogue_holds_the_twenty_codes_and_the_whole_vendor_library() {
        assert_eq!(SWITCHES.len(), 146, "20 códigos + 126 membros da biblioteca");
        let mut keys: Vec<&str> = SWITCHES.iter().map(|entry| entry.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 146, "código de produção repetido");
        for entry in SWITCHES {
            assert!(!entry.name_en.trim().is_empty());
            assert!(!entry.source.trim().is_empty(), "{} sem origem", entry.key);
        }
        // The bundle publishes 136 distinct Chinese switch names; the 20 codes
        // name 10 of them, the library brings the other 126.
        let chinese: HashSet<&str> = SWITCHES.iter().filter_map(|entry| entry.name_cn).collect();
        assert_eq!(
            chinese.len(),
            VENDOR_LIBRARY_ENTRIES,
            "a biblioteca do bundle tem {VENDOR_LIBRARY_ENTRIES} nomes"
        );
        // The names the task cites exist as real entries.
        assert!(SWITCHES.iter().any(|entry| entry.name_en == "Magnetic Jade"));
        assert!(SWITCHES.iter().any(|entry| entry.name_en == "Magneto King Switch"));
        assert!(SWITCHES.iter().any(|entry| entry.name_en.contains("Haimu")));
        assert!(SWITCHES.iter().any(|entry| entry.name_en == "Outemu"));
    }

    #[test]
    fn library_entries_keep_the_vendor_name_and_their_source() {
        let max = SWITCHES
            .iter()
            .find(|entry| entry.key == "switchType64")
            .expect("switchType64 na biblioteca");
        assert_eq!(max.name_cn, Some("磁玉Max"));
        assert_eq!(max.name_en, "Magnetic Jade Max");
        assert!(max.source.contains("index.e985458e.js:40"), "{}", max.source);
        // A name the English locale does not publish stays Chinese.
        let zh_only = SWITCHES
            .iter()
            .find(|entry| entry.name_cn == Some("桃晶"))
            .expect("桃晶 na biblioteca");
        assert_eq!(zh_only.name_en, "桃晶");
        assert_eq!(zh_only.manufacturer, None);
    }

    #[test]
    fn search_is_case_insensitive_and_matches_names_codes_and_makers() {
        assert!(search("jade").len() >= 4);
        assert_eq!(search("JADE"), search("jade"));
        let magnus = search("magneto");
        assert!(magnus.iter().any(|entry| entry.key == "rlwTc1"));
        assert!(magnus.iter().any(|entry| entry.key == "type5"));
        assert!(search("haimu").iter().all(|entry| entry.manufacturer == Some("Haimu")));
        assert_eq!(search("rlwTc1").len(), 1);
        assert!(search("磁玉").len() >= 2);
        // New library names are findable by English, Chinese and key.
        assert_eq!(search("magnetic jade max").len(), 1);
        assert_eq!(search("磁玉max").len(), 1);
        assert_eq!(search("switchType64").len(), 1);
        assert!(search("kaihua").len() >= 2);
        assert_eq!(search("").len(), 146, "busca vazia mostra o catálogo inteiro");
        assert!(search("inexistente-xyz").is_empty());
    }

    #[test]
    fn grouping_puts_named_manufacturers_first_and_the_unnamed_group_last() {
        let groups = grouped();
        let names: Vec<&str> = groups.iter().map(|(name, _)| *name).collect();
        assert_eq!(names.last(), Some(&NO_MANUFACTURER));
        assert!(names.contains(&"RLW"));
        assert!(names.contains(&"EPOMAKER"));
        assert!(names.contains(&"Haimu"));
        assert!(names.contains(&"Outemu"));
        let total: usize = groups.iter().map(|(_, list)| list.len()).sum();
        assert_eq!(total, 146, "agrupar não pode perder nem duplicar entrada");
        let rlw = groups.iter().find(|(name, _)| *name == "RLW").unwrap();
        assert!(rlw.1.iter().any(|entry| entry.name_en == "Magnetic Jade"));
    }

    #[test]
    fn chinese_names_translate_only_where_the_dictionary_spells_them() {
        assert_eq!(catalog_name_for_cn("磁玉"), Some("Magnetic Jade"));
        assert_eq!(catalog_name_for_cn("磁玉pro"), Some("Jade Pro"));
        assert_eq!(catalog_name_for_cn("磁玉gaming"), Some("Magnetic Jade Gaming"));
        assert_eq!(catalog_name_for_cn("云玉磁轴"), Some("Yunyu Magnetic"));
        assert_eq!(catalog_name_for_cn("天王"), Some("Heavenly King"));
        // The library extends the dictionary the codes already carried.
        assert_eq!(catalog_name_for_cn("高特"), Some("Outemu"));
        assert_eq!(catalog_name_for_cn("赤霄轴"), Some("Red Sky Axis"));
        assert_eq!(catalog_name_for_cn("桃晶"), Some("桃晶"));
        assert_eq!(catalog_name_for_cn("不存在的轴"), None);
    }

    #[test]
    fn the_board_comparison_marks_what_is_declared_only() {
        let declared = vec![
            "磁玉".to_string(),
            "高特".to_string(),
            "磁玉".to_string(),
            "不存在的轴".to_string(),
        ];
        let rows = board_vs_catalog(&declared);
        assert_eq!(rows.len(), 3, "nome repetido não duplica a linha");
        let jade = &rows[0];
        assert_eq!(jade.catalog_name, Some("Magnetic Jade"));
        assert_eq!(jade.manufacturer, Some("RLW"));
        assert!(jade.in_catalog);
        let gaote = &rows[1];
        assert_eq!(gaote.declared, "高特");
        assert_eq!(gaote.catalog_name, Some("Outemu"));
        assert!(gaote.in_catalog, "a biblioteca nomeia 高特");
        assert!(!rows[2].in_catalog, "declarado pela placa ≠ entrada do catálogo");
        assert!(manufacturer_counts().iter().any(|(name, count)| *name == "RLW" && *count >= 5));
    }
}
