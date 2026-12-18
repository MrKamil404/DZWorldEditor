//! Things older versions of the editor would fail on, kept in a field of their own.
//!
//! A version that meets an enum variant it does not know cannot read the whole file. So whatever
//! holds a new variant is taken out of its list when saving, into a field older versions skip,
//! with its place in the list, and put back when loading.
use serde::de::{Deserialize, DeserializeOwned, Deserializer};

/// The items without those `apart` picks, and those with their places in the list.
pub fn split<T>(all: Vec<T>, apart: impl Fn(&T) -> bool) -> (Vec<T>, Vec<(usize, T)>) {
    let (mut rest, mut taken) = (Vec::new(), Vec::new());
    for (k, item) in all.into_iter().enumerate() {
        if apart(&item) {
            taken.push((k, item));
        } else {
            rest.push(item);
        }
    }
    (rest, taken)
}

/// The list [`split`] was given.
pub fn join<T>(mut rest: Vec<T>, mut taken: Vec<(usize, T)>) -> Vec<T> {
    taken.sort_by_key(|t| t.0);
    for (k, item) in taken {
        let at = k.min(rest.len());
        rest.insert(at, item);
    }
    rest
}

/// Reads items taken apart, leaving out those this version does not know either, so that a file
/// of a later version still opens. Use it with `#[serde(deserialize_with = "crate::apart::known")]`.
pub fn known<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<(usize, T)>, D::Error> {
    let mut raw = Vec::<(usize, serde_json::Value)>::deserialize(d)?;
    raw.sort_by_key(|r| r.0);
    let (mut out, mut dropped) = (Vec::new(), 0);
    for (k, v) in raw {
        match serde_json::from_value(v) {
            // Its place in the list without those left out before it.
            Ok(item) => out.push((k.saturating_sub(dropped), item)),
            Err(_) => dropped += 1,
        }
    }
    Ok(out)
}

/// Reads a plain list, leaving out the items this version does not know, such as a kind of
/// step added later. Use it with `#[serde(deserialize_with = "crate::apart::known_items")]`.
pub fn known_items<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    let raw = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(raw.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_is_taken_apart_goes_back_to_its_place() {
        let (rest, taken) = super::split(vec![1, 2, 3, 4, 5], |n| n % 2 == 0);
        assert_eq!((&rest, &taken), (&vec![1, 3, 5], &vec![(1, 2), (3, 4)]));
        assert_eq!(super::join(rest, taken), vec![1, 2, 3, 4, 5]);
        // An item whose neighbours were left out still lands in the list.
        assert_eq!(super::join(vec![1], vec![(9, 2)]), vec![1, 2]);
    }

    #[test]
    fn items_of_a_later_version_are_left_out() {
        #[derive(serde::Deserialize, Debug, PartialEq)]
        enum Kind {
            Known,
        }
        #[derive(serde::Deserialize)]
        struct File {
            #[serde(deserialize_with = "super::known")]
            newer: Vec<(usize, Kind)>,
        }
        let f: File = serde_json::from_str(r#"{"newer":[[0,"Later"],[2,"Known"]]}"#).unwrap();
        assert_eq!(f.newer, vec![(1, Kind::Known)], "one place less, for the one left out before it");
    }
}
