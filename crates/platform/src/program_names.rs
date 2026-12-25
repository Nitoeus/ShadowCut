//! Games made with the Unreal Engine say so in the names of their programs.

/// What the engine adds to the name of the game.
pub const ENGINE_ENDINGS: [&str; 3] = ["-Win64-Shipping", "-WinGDK-Shipping", "-Win32-Shipping"];

/// The name of a game from that of its program, such as `VALORANT` from
/// `VALORANT-Win64-Shipping`.
pub fn without_engine(program: &str) -> &str {
    let plain = ENGINE_ENDINGS.iter().find_map(|ending| {
        let (name, end) = program.split_at_checked(program.len().checked_sub(ending.len())?)?;
        end.eq_ignore_ascii_case(ending).then_some(name)
    });
    plain.filter(|name| !name.is_empty()).unwrap_or(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_only_the_name_of_the_game() {
        assert_eq!(without_engine("VALORANT-Win64-Shipping"), "VALORANT");
        assert_eq!(without_engine("Racer-wingdk-shipping"), "Racer");
        for name in ["ELDEN RING", "-Win64-Shipping", "Işık", ""] {
            assert_eq!(without_engine(name), name);
        }
    }
}
