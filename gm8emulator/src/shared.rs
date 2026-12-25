use serde::{Deserialize, Serialize};
use std::{
    ops::{Deref, DerefMut},
    rc::Rc,
};

/// A Box which is cheap to clone. The value is only copied once a clone gets modified while there are others.
/// It's serialized the same way as a Box.
#[derive(Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Shared<T>(Rc<T>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Rc::new(value))
    }

    /// Whether neither of them was modified since one got cloned from the other.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> AsRef<T> for Shared<T> {
    fn as_ref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> AsMut<T> for Shared<T> {
    fn as_mut(&mut self) -> &mut T {
        Rc::make_mut(&mut self.0)
    }
}

impl<T> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.as_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_when_modified() {
        let mut a = Shared::new(vec![1]);
        let b = a.clone();
        assert!(a.ptr_eq(&b));
        a.push(2);
        assert!(!a.ptr_eq(&b));
        assert_eq!((a.len(), b.len()), (2, 1));
    }

    #[test]
    fn serialized_like_box() {
        let value = vec![Some(vec![1u32, 2]), None];
        let boxed: Vec<_> = value.iter().cloned().map(|v| v.map(Box::new)).collect();
        let shared: Vec<_> = value.iter().cloned().map(|v| v.map(Shared::new)).collect();
        assert_eq!(bincode::serialize(&boxed).unwrap(), bincode::serialize(&shared).unwrap());
    }
}
