pub fn narrow(value: u32) -> u32 {
    const LIMIT: u32 = 4;
    fn adjust(value: u32) -> u32 {
        let increment = 1;
        value + increment
    }
    adjust(value).min(LIMIT)
}

pub fn wide(value: u32) -> u32 {
    const LIMIT: u32 = 8;
    fn adjust(value: u32) -> u32 {
        value * 2
    }
    adjust(value).min(LIMIT)
}

pub struct Small;
pub struct Large;

impl Small {
    pub fn size() -> u32 {
        const SIZE: u32 = 16;
        SIZE
    }
}

impl Large {
    pub fn size() -> u32 {
        const SIZE: u32 = 32;
        SIZE
    }
}

#[cfg(test)]
mod tests {
    use super::{narrow, wide};

    #[test]
    fn narrow_limit() {
        const EXPECTED: u32 = 4;
        assert_eq!(narrow(6), EXPECTED);
    }

    #[test]
    fn wide_limit() {
        const EXPECTED: u32 = 8;
        assert_eq!(wide(6), EXPECTED);
    }
}
