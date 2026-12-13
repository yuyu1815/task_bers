//! Keep a stable cycle while the OS reorders windows after each activation.
#[derive(Default)]
pub struct Cycle {
    owner: String,
    order: Vec<(i32, u64)>,
    last: Option<(i32, u64)>,
}
impl Cycle {
    pub fn next(&mut self, owner: &str, ids: &[(i32, u64)], active: bool) -> usize {
        if ids.is_empty() {
            self.clear();
            return 0;
        }
        if self.owner != owner || !active {
            self.clear();
            owner.clone_into(&mut self.owner);
        }
        self.order.retain(|a| ids.contains(a));
        for &id in ids {
            if !self.order.contains(&id) {
                self.order.push(id);
            }
        }
        let prev = self.last.or_else(|| active.then_some(ids[0]));
        let n = prev
            .and_then(|id| self.order.iter().position(|v| *v == id))
            .map_or(0, |i| (i + 1) % self.order.len());
        self.last = Some(self.order[n]);
        ids.iter().position(|v| *v == self.order[n]).unwrap_or(0)
    }
    pub fn clear(&mut self) {
        self.order.clear();
        self.owner.clear();
        self.last = None;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_changes_do_not_reorder_the_cycle() {
        let mut c = Cycle::default();
        let (a, b, d, e) = ((10, 1), (10, 2), (10, 3), (10, 4));
        assert_eq!(c.next("browser", &[a, b, d], false), 0);
        assert_eq!(c.next("browser", &[a, b, d], true), 1);
        assert_eq!(c.next("browser", &[b, a, d], true), 2);
        assert_eq!(c.next("browser", &[d, b, a], true), 2);
        assert_eq!(c.next("browser", &[a, d, e], true), 1);
        assert_eq!(c.next("browser", &[d, a, e], true), 2);
        assert_eq!(c.next("mail", &[a, b], true), 1);
        assert_eq!(c.next("mail", &[b, a], false), 0);
    }
}
