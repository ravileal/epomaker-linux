//! The supplier's own switch catalogue — 20 `shaftTypes` the vendor app names,
//! plus the Chinese names the model records use.
//!
//! Source: the vendor bundle's `settings.shaftTypes` block
//! (`re/vendor/index-DOA6YhL7.js`, also mirrored in `index.beauty.js`), which
//! keys each switch by its production code and carries the display name per
//! language. The model records publish `switchTypes` as Chinese names
//! (`磁玉`, `万磁王`, …); [`catalog_name_for_cn`] only translates the pairs the
//! vendor dictionary spells out, so a name with no published translation stays
//! unnamed instead of guessed.
//!
//! A manufacturer is only recorded when the data names one: the `rlw*`
//! production codes are the 睿联威 (Ruilianwei) line, `epomaker*` is EPOMAKER,
//! and the English names that literally say Outemu/Haimu belong to them.
//! Everything else is grouped under "sem fabricante declarado".

/// One switch the supplier names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogSwitch {
    /// Supplier production code (`rlwCy1`, `type2`, …).
    pub key: &'static str,
    /// English display name from the vendor dictionary.
    pub name_en: &'static str,
    /// Chinese name the model records publish, when the vendor dictionary
    /// spells the same switch.
    pub name_cn: Option<&'static str>,
    /// Manufacturer, only where the data names one.
    pub manufacturer: Option<&'static str>,
}

/// The 20 entries of the supplier's `shaftTypes` block.
pub const SWITCHES: [CatalogSwitch; 20] = [
    CatalogSwitch {
        key: "epomakerCreamyJadeMagnetic",
        name_en: "EPOMAKER Creamy Jade Magnetic",
        name_cn: None,
        manufacturer: Some("EPOMAKER"),
    },
    CatalogSwitch {
        key: "rlwCy1",
        name_en: "Magnetic Jade",
        name_cn: Some("磁玉"),
        manufacturer: Some("RLW"),
    },
    CatalogSwitch {
        key: "rlwCy1Switch",
        name_en: "Magnetic Jade Switch",
        name_cn: None,
        manufacturer: Some("RLW"),
    },
    CatalogSwitch {
        key: "rlwTc1",
        name_en: "Magneto King Switch",
        name_cn: None,
        manufacturer: Some("RLW"),
    },
    CatalogSwitch {
        key: "rlwHmb",
        name_en: "Haimu Ice Jade Switch",
        name_cn: Some("冰玉"),
        manufacturer: Some("Haimu"),
    },
    CatalogSwitch {
        key: "rlwCyg",
        name_en: "Magnetic Jade Gaming",
        name_cn: Some("磁玉gaming"),
        manufacturer: Some("RLW"),
    },
    CatalogSwitch {
        key: "rlwGw1",
        name_en: "Porcelain White",
        name_cn: Some("磁白轴"),
        manufacturer: Some("RLW"),
    },
    CatalogSwitch {
        key: "rlwMl2",
        name_en: "ML2",
        name_cn: None,
        manufacturer: Some("RLW"),
    },
    CatalogSwitch {
        key: "yunyu",
        name_en: "Yunyu Magnetic",
        name_cn: Some("云玉磁轴"),
        manufacturer: None,
    },
    CatalogSwitch {
        key: "taishan",
        name_en: "Taishan",
        name_cn: Some("泰山轴"),
        manufacturer: None,
    },
    CatalogSwitch {
        key: "jadePro",
        name_en: "Jade Pro",
        name_cn: Some("磁玉pro"),
        manufacturer: None,
    },
    CatalogSwitch {
        key: "wanci",
        name_en: "Wanci King",
        name_cn: Some("万磁王"),
        manufacturer: None,
    },
    CatalogSwitch {
        key: "type0",
        name_en: "Outemu",
        name_cn: None,
        manufacturer: Some("Outemu"),
    },
    CatalogSwitch {
        key: "type1",
        name_en: "Magnetic Jade",
        name_cn: Some("磁玉"),
        manufacturer: None,
    },
    CatalogSwitch {
        key: "type2",
        name_en: "Magnetic Jade Pro",
        name_cn: Some("磁玉pro"),
        manufacturer: None,
    },
    CatalogSwitch {
        key: "type3",
        name_en: "Magnetic Jade Gaming",
        name_cn: Some("磁玉gaming"),
        manufacturer: None,
    },
    CatalogSwitch {
        key: "type4",
        name_en: "Heavenly King",
        name_cn: Some("天王"),
        manufacturer: None,
    },
    CatalogSwitch {
        key: "type5",
        name_en: "Magneto",
        name_cn: None,
        manufacturer: None,
    },
    CatalogSwitch {
        key: "type6",
        name_en: "Outemu Silent",
        name_cn: Some("高特静音磁轴"),
        manufacturer: Some("Outemu"),
    },
    CatalogSwitch {
        key: "type7",
        name_en: "Ice Jade",
        name_cn: Some("冰玉"),
        manufacturer: None,
    },
];

/// Group heading for entries whose maker the data does not name.
pub const NO_MANUFACTURER: &str = "sem fabricante declarado";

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
                .map(|name| name.contains(query.as_str()))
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
/// different production codes.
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

/// Translate a Chinese `switchTypes` name into the supplier's English display
/// name, but only for the pairs the vendor dictionary publishes.
pub fn catalog_name_for_cn(name: &str) -> Option<&'static str> {
    let name = name.trim();
    SWITCHES
        .iter()
        .find(|entry| entry.name_cn == Some(name))
        .map(|entry| entry.name_en)
}

/// One declared name, matched against the supplier catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredSwitch {
    /// The raw name from the model record.
    pub declared: String,
    /// English catalogue name, when the vendor dictionary names this switch.
    pub catalog_name: Option<&'static str>,
    pub manufacturer: Option<&'static str>,
    /// `true` when the English name is one of the 20 catalogue entries.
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

    #[test]
    fn the_catalogue_has_the_twenty_supplier_entries_with_unique_codes() {
        assert_eq!(SWITCHES.len(), 20);
        let mut keys: Vec<&str> = SWITCHES.iter().map(|entry| entry.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 20, "código de produção repetido");
        for entry in SWITCHES {
            assert!(!entry.name_en.trim().is_empty());
        }
        // The names the task cites exist as real entries.
        assert!(SWITCHES.iter().any(|entry| entry.name_en == "Magnetic Jade"));
        assert!(SWITCHES.iter().any(|entry| entry.name_en == "Magneto King Switch"));
        assert!(SWITCHES.iter().any(|entry| entry.name_en.contains("Haimu")));
        assert!(SWITCHES.iter().any(|entry| entry.name_en == "Outemu"));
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
        assert_eq!(search("").len(), 20, "busca vazia mostra o catálogo inteiro");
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
        assert_eq!(total, 20, "agrupar não pode perder nem duplicar entrada");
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
        // `高特` is a maker the supplier's shaft list does not carry by name.
        assert_eq!(catalog_name_for_cn("高特"), None);
        assert_eq!(catalog_name_for_cn("赤霄轴"), None);
    }

    #[test]
    fn the_board_comparison_marks_what_is_declared_only() {
        let declared = vec![
            "磁玉".to_string(),
            "高特".to_string(),
            "磁玉".to_string(),
            "赤霄轴".to_string(),
        ];
        let rows = board_vs_catalog(&declared);
        assert_eq!(rows.len(), 3, "nome repetido não duplica a linha");
        let jade = &rows[0];
        assert_eq!(jade.catalog_name, Some("Magnetic Jade"));
        assert_eq!(jade.manufacturer, Some("RLW"));
        assert!(jade.in_catalog);
        let gaote = &rows[1];
        assert_eq!(gaote.declared, "高特");
        assert!(gaote.catalog_name.is_none());
        assert!(!gaote.in_catalog, "declarado pela placa ≠ entrada do catálogo");
        assert!(!rows[2].in_catalog);
        assert!(manufacturer_counts().iter().any(|(name, count)| *name == "RLW" && *count >= 5));
    }
}
