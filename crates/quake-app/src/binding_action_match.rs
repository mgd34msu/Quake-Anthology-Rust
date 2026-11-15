
// ---------------------------------------------------------------------------
// Binding action matcher
// ---------------------------------------------------------------------------
//
// Port of `bindingMatchesAction`/`sameTarget` (`ui/settings/bindings.ts`):
// an action target matches when action kinds and names align, or command
// text aligns exactly, or the optional per-action matcher accepts it.

/// Binding target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindingTarget {
    Action(String),
    Command(String),
}

/// `sameTarget`: action/action compares names; command/command compares
/// text; mixed kinds never match.
pub fn same_target(a: &BindingTarget, b: &BindingTarget) -> bool {
    a == b
}

/// `bindingMatchesAction`: same target, or the optional matcher accepts.
pub fn binding_matches_action(
    target: &BindingTarget,
    action: &BindingTarget,
    matches: Option<&dyn Fn(&BindingTarget) -> bool>,
) -> bool {
    same_target(target, action) || matches.map(|matcher| matcher(action)).unwrap_or(false)
}

#[cfg(test)]
mod tests_bam {
    use super::*;

    #[test]
    fn matcher() {
        assert!(binding_matches_action(
            &BindingTarget::Action("jump".into()),
            &BindingTarget::Action("jump".into()),
            None
        ));
        assert!(!binding_matches_action(
            &BindingTarget::Action("jump".into()),
            &BindingTarget::Command("jump".into()),
            None
        ));
        assert!(binding_matches_action(
            &BindingTarget::Command("use x".into()),
            &BindingTarget::Command("use y".into()),
            Some(&|t: &BindingTarget| t == &BindingTarget::Command("use y".into()))
        ));
        assert!(!binding_matches_action(
            &BindingTarget::Command("use x".into()),
            &BindingTarget::Command("use y".into()),
            Some(&|_: &BindingTarget| false)
        ));
    }
}
