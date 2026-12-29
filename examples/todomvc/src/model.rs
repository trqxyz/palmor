use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct Todo {
    pub id: u32,
    pub title: String,
    pub done: bool,
}

#[derive(Default)]
pub struct Todos {
    pub items: Vec<Todo>,
    last_id: u32,
}

impl Todos {
    pub fn add(&mut self, title: &str) -> bool {
        let title = title.trim();
        if !title.is_empty() {
            self.last_id += 1;
            self.items.push(Todo {
                id: self.last_id,
                title: title.into(),
                done: false,
            });
        }
        !title.is_empty()
    }
    /// An empty title removes the todo
    pub fn rename(&mut self, id: u32, title: &str) {
        match title.trim() {
            "" => self.remove(id),
            title => self
                .items
                .iter_mut()
                .filter(|t| t.id == id)
                .for_each(|t| t.title = title.into()),
        }
    }
    pub fn set_done(&mut self, id: u32, done: bool) {
        self.items
            .iter_mut()
            .filter(|t| t.id == id)
            .for_each(|t| t.done = done);
    }
    pub fn set_all(&mut self, done: bool) {
        self.items.iter_mut().for_each(|t| t.done = done);
    }
    pub fn remove(&mut self, id: u32) {
        self.items.retain(|t| t.id != id);
    }
    pub fn clear_completed(&mut self) {
        self.items.retain(|t| !t.done);
    }
    pub fn left(&self) -> usize {
        self.items.iter().filter(|t| !t.done).count()
    }
}
