//! Many things selected at once: `selected` leads, `also` holds the rest.
//! Shift+click toggles a thing in or out; a plain click selects it alone.

use super::Editor;

impl Editor {
    /// Everything selected that exists: the primary first, each once.
    pub fn selection(&self) -> Vec<u64> {
        let Some(s) = &self.scene else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for id in self.selected.into_iter().chain(self.also.iter().copied()) {
            if s.get(id).is_some() && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    /// Whether `id` is selected (first or among the rest).
    pub fn is_selected(&self, id: u64) -> bool {
        self.selected == Some(id) || self.also.contains(&id)
    }

    /// Select `id` alone, or nothing.
    pub(super) fn select(&mut self, id: Option<u64>) {
        self.selected = id;
        self.also.clear();
    }

    /// Select these, the first leading.
    pub(super) fn select_all(&mut self, ids: &[u64]) {
        self.selected = ids.first().copied();
        self.also = ids.iter().skip(1).copied().collect();
    }

    /// Make `id` the primary: if it was selected the rest stay, else it
    /// is selected alone.
    pub(super) fn lead(&mut self, id: u64) {
        if !self.is_selected(id) {
            return self.select(Some(id));
        }
        self.also.retain(|a| *a != id);
        if let Some(old) = self.selected.replace(id)
            && old != id
        {
            self.also.insert(0, old);
        }
    }

    /// Shift+click: `id` joins the selection, or leaves it (the next one
    /// then leads).
    pub(super) fn toggle(&mut self, id: u64) {
        if self.selected == Some(id) {
            self.selected = (!self.also.is_empty()).then(|| self.also.remove(0));
        } else if let Some(k) = self.also.iter().position(|a| *a == id) {
            self.also.remove(k);
        } else if self.selected.is_none() {
            self.selected = Some(id);
        } else {
            self.also.push(id);
        }
    }

    /// The selection less anything inside another selected thing (a
    /// group's things go with it), primary first.
    pub(crate) fn roots(&self) -> Vec<u64> {
        let Some(s) = &self.scene else {
            return Vec::new();
        };
        let sel = self.selection();
        sel.iter()
            .copied()
            .filter(|id| !s.ancestry(*id)[1..].iter().any(|a| sel.contains(a)))
            .collect()
    }

    /// What a menu action on `id` takes: the selection if `id` is in it,
    /// else `id` alone.
    pub(super) fn acting_on(&self, id: u64) -> Vec<u64> {
        if self.is_selected(id) {
            self.roots()
        } else {
            vec![id]
        }
    }

    /// Drop selected things that no longer exist (after undo or a delete);
    /// the next one leads if the first went.
    pub(super) fn prune_selection(&mut self) {
        let Some(s) = &self.scene else {
            return self.select(None);
        };
        self.also.retain(|id| s.get(*id).is_some());
        if self.selected.is_some_and(|id| s.get(id).is_none()) {
            self.selected = (!self.also.is_empty()).then(|| self.also.remove(0));
        }
    }
}
