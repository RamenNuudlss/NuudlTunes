//! The styles a user can pick, named after the broths and toppings they are coloured like. Each
//! has a light and a dark palette (see `ui::theme`).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreset {
    #[default]
    BlackGarlic,
    Shoyu,
    SpicyMiso,
    Tonkotsu,
    Nori,
    Narutomaki,
    Shio,
}

impl ThemePreset {
    pub const ALL: [Self; 7] = [Self::BlackGarlic, Self::Shoyu, Self::SpicyMiso, Self::Tonkotsu, Self::Nori, Self::Narutomaki, Self::Shio];

    /// The saved name of the preset.
    pub fn key(self) -> &'static str {
        match self {
            Self::BlackGarlic => "black-garlic",
            Self::Shoyu => "shoyu",
            Self::SpicyMiso => "spicy-miso",
            Self::Tonkotsu => "tonkotsu",
            Self::Nori => "nori",
            Self::Narutomaki => "narutomaki",
            Self::Shio => "shio",
        }
    }

    /// The preset saved as `key`; a Flacora theme becomes the style nearest to it.
    pub fn from_key(key: &str) -> Self {
        let old = match key {
            "butter" => Some(Self::Shoyu),
            "chocolate" | "stone" => Some(Self::Tonkotsu),
            "matcha" => Some(Self::Nori),
            "y2k" => Some(Self::Narutomaki),
            _ => None,
        };
        old.or_else(|| Self::ALL.into_iter().find(|preset| preset.key() == key)).unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BlackGarlic => "Black Garlic",
            Self::Shoyu => "Shoyu",
            Self::SpicyMiso => "Spicy Miso",
            Self::Tonkotsu => "Tonkotsu",
            Self::Nori => "Nori",
            Self::Narutomaki => "Narutomaki",
            Self::Shio => "Shio",
        }
    }

    /// Whether this preset keeps its dark palette in light mode too.
    pub fn always_dark(self) -> bool {
        self == Self::SpicyMiso
    }
}
