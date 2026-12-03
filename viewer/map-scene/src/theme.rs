#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub background: [u8; 4],
    pub edge: [u8; 4],
    pub card: [u8; 4],
    pub border: [u8; 4],
    pub text: [u8; 4],
    pub selection: [u8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    TokyoNight,
    Catppuccin,
    Dracula,
}

impl Theme {
    #[must_use]
    pub const fn palette(self) -> Palette {
        match self {
            Self::TokyoNight => Palette {
                background: [26, 27, 38, 255],
                edge: [122, 162, 247, 112],
                card: [36, 40, 59, 255],
                border: [86, 95, 137, 255],
                text: [192, 202, 245, 255],
                selection: [122, 162, 247, 255],
            },
            Self::Catppuccin => Palette {
                background: [30, 30, 46, 255],
                edge: [137, 180, 250, 112],
                card: [49, 50, 68, 255],
                border: [88, 91, 112, 255],
                text: [205, 214, 244, 255],
                selection: [203, 166, 247, 255],
            },
            Self::Dracula => Palette {
                background: [40, 42, 54, 255],
                edge: [189, 147, 249, 112],
                card: [56, 58, 76, 255],
                border: [98, 114, 164, 255],
                text: [248, 248, 242, 255],
                selection: [255, 121, 198, 255],
            },
        }
    }
}
