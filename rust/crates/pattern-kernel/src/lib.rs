pub fn schema_version() -> u32 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_current_schema_version() {
        assert_eq!(schema_version(), 1);
    }
}
