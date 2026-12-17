use anyhow::{bail, Result};
use std::process::Command;

/// Cargo feature selection, shared by probing and judging.
#[derive(Debug, Clone, Default)]
pub struct Features {
    pub no_default: bool,
    pub names: Vec<String>,
}

impl Features {
    pub fn validate(&self) -> Result<()> {
        for name in &self.names {
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-+.".contains(&b))
                || !name.as_bytes()[0].is_ascii_alphanumeric()
            {
                bail!("invalid feature name");
            }
        }
        Ok(())
    }

    pub fn apply(&self, command: &mut Command) -> Result<()> {
        self.validate()?;
        if self.no_default {
            command.arg("--no-default-features");
        }
        for name in &self.names {
            command.arg("--features").arg(name);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_separate_and_invalid_names_are_rejected() {
        let features = Features {
            no_default: true,
            names: vec!["one-two".into(), "other".into()],
        };
        let mut cmd = Command::new("cargo");
        features.apply(&mut cmd).unwrap();
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "--no-default-features",
                "--features",
                "one-two",
                "--features",
                "other"
            ]
        );
        for name in ["", "--help", "a b", "a,b", "$(x)", "a/b"] {
            assert!(Features {
                no_default: false,
                names: vec![name.into()]
            }
            .validate()
            .is_err());
        }
    }
}
