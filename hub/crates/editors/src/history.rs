/// Undo steps as whole snapshots: simple, and small enough for maps and boards.
pub struct History<T> {
    current: T,
    saved: T,
    undo: Vec<T>,
    redo: Vec<T>,
}

const MAX_STEPS: usize = 100;

impl<T: Clone + PartialEq> History<T> {
    pub fn new(value: T) -> Self {
        Self {
            saved: value.clone(),
            current: value,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn get(&self) -> &T {
        &self.current
    }

    /// One undoable change.
    pub fn edit(&mut self, change: impl FnOnce(&mut T)) {
        let before = self.current.clone();
        change(&mut self.current);
        self.push(before);
    }

    /// Changes without an undo step, for the frames of a drag. End it with [`Self::push`].
    pub fn live(&mut self) -> &mut T {
        &mut self.current
    }

    pub fn push(&mut self, before: T) {
        if before == self.current {
            return;
        }
        self.undo.push(before);
        self.redo.clear();
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.redo
                .push(std::mem::replace(&mut self.current, previous));
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.current, next));
        }
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.current.clone();
    }

    pub fn is_dirty(&self) -> bool {
        self.saved != self.current
    }
}
