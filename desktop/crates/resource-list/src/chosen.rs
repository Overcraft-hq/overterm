//! Which rows are chosen, by name: they stay chosen wherever they move to.

use std::collections::HashSet;
use std::hash::Hash;

#[derive(Debug, Clone)]
pub struct Chosen<K> {
    names: HashSet<K>,
    /// The one that the keys go on from.
    lead: Option<K>,
    /// Where a range begins.
    anchor: Option<K>,
    /// Where the lead was last: the keys go on from there once it is gone.
    pub(crate) place: usize,
}

impl<K> Default for Chosen<K> {
    fn default() -> Self {
        Self { names: HashSet::new(), lead: None, anchor: None, place: 0 }
    }
}

impl<K: Clone + Eq + Hash> Chosen<K> {
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn contains(&self, name: &K) -> bool {
        self.names.contains(name)
    }

    pub fn lead(&self) -> Option<&K> {
        self.lead.as_ref()
    }

    /// The only one that is chosen.
    pub fn single(&self) -> Option<&K> {
        self.names.iter().next().filter(|_| self.names.len() == 1)
    }

    /// In no order: [`chosen_names`](crate::chosen_names) has the rows'.
    pub fn iter(&self) -> impl Iterator<Item = &K> {
        self.names.iter()
    }

    pub(crate) fn anchor(&self) -> Option<&K> {
        self.anchor.as_ref()
    }

    /// Whether that is news.
    pub fn one(&mut self, name: K) -> bool {
        let is_news = self.single() != Some(&name);
        self.names.clear();
        self.names.insert(name.clone());
        self.lead = Some(name.clone());
        self.anchor = Some(name);
        is_news
    }

    pub fn clear(&mut self) -> bool {
        let is_news = !self.names.is_empty();
        self.names.clear();
        self.lead = None;
        self.anchor = None;
        is_news
    }

    /// One more, or one fewer.
    pub fn toggle(&mut self, name: K) {
        if !self.names.remove(&name) {
            self.names.insert(name.clone());
        }
        self.lead = Some(name.clone());
        self.anchor = Some(name);
    }

    /// A range, from where one began.
    pub(crate) fn range(&mut self, names: impl IntoIterator<Item = K>, lead: K) {
        self.names = names.into_iter().collect();
        self.anchor.get_or_insert_with(|| lead.clone());
        self.lead = Some(lead);
    }

    /// Only those that are still there. Whether one went.
    pub fn keep(&mut self, is_there: impl Fn(&K) -> bool) -> bool {
        let before = self.names.len();
        self.names.retain(&is_there);
        for one in [&mut self.lead, &mut self.anchor] {
            *one = one.take().filter(&is_there);
        }
        self.names.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_gone_is_not_chosen() {
        let mut chosen = Chosen::default();
        assert!(chosen.one(3) && !chosen.one(3) && chosen.single() == Some(&3));
        chosen.toggle(5);
        assert_eq!((chosen.len(), chosen.single(), chosen.lead()), (2, None, Some(&5)));
        assert!(!chosen.keep(|_| true) && chosen.keep(|it| *it != 5));
        assert_eq!((chosen.single(), chosen.lead(), chosen.anchor()), (Some(&3), None, None));
        chosen.toggle(3);
        assert!(chosen.is_empty() && !chosen.clear());
    }
}
