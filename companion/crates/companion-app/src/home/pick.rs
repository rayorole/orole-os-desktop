//! Which bot or project the next message is for.

/// Once it is on screen it stays, whatever happens in the lists, until the owner chooses another one or it was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub id: String,
    pub name: String,
    /// The owner chose it or wrote for it, so nothing else takes its place by itself.
    meant: bool,
    /// It is not in the list any more.
    pub gone: bool,
}

impl Pick {
    pub fn by_owner(id: String, name: String) -> Self {
        Self { id, name, meant: true, gone: false }
    }

    /// Looks again after the list changed. `last` is the id that was used last, and `written` whether there is text.
    pub fn follow(now: Option<Self>, list: &[(String, String)], last: &str, written: bool) -> Option<Self> {
        let find = |id: &str| list.iter().find(|(each, _)| each == id);
        if let Some(now) = now {
            if let Some((_, name)) = find(&now.id) {
                return Some(Self { name: name.clone(), gone: false, ..now });
            }
            if now.meant || written {
                return Some(Self { meant: true, gone: true, ..now });
            }
        }
        let (id, name) = find(last).or(list.first())?.clone();
        Some(Self { id, name, meant: false, gone: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(ids: &str) -> Vec<(String, String)> {
        ids.chars().map(|id| (id.to_string(), id.to_uppercase().to_string())).collect()
    }

    fn id(pick: &Option<Pick>) -> &str {
        pick.as_ref().map_or("", |pick| &pick.id)
    }

    #[test]
    fn it_is_the_last_one_or_the_first_and_then_stays() {
        assert_eq!(Pick::follow(None, &[], "a", false), None);
        assert_eq!(id(&Pick::follow(None, &list("ab"), "b", false)), "b");
        let first = Pick::follow(None, &list("ab"), "gone", false);
        assert_eq!(id(&first), "a");
        assert_eq!(id(&Pick::follow(first, &list("ba"), "b", false)), "a");
    }

    #[test]
    fn only_one_that_nobody_meant_is_replaced() {
        let shown = || Pick::follow(None, &list("ab"), "", false);
        assert_eq!(id(&Pick::follow(shown(), &list("b"), "", false)), "b");
        for (pick, written) in [(shown(), true), (Some(Pick::by_owner("a".into(), "A".into())), false)] {
            let gone = Pick::follow(pick, &list("b"), "b", written);
            assert!(gone.as_ref().is_some_and(|pick| pick.gone && pick.id == "a"));
            let still = Pick::follow(gone, &list("b"), "b", false);
            assert!(still.as_ref().is_some_and(|pick| pick.gone), "also when the text is taken away");
            assert!(Pick::follow(still, &list("ba"), "", false).is_some_and(|pick| !pick.gone));
        }
    }
}
