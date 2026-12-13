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

/// A running-only button may move within the unpinned group. This order
/// lives only while those apps are running, never in the pins preference.
#[derive(Default)]
pub struct RunningOrder(Vec<String>);
impl RunningOrder {
    pub fn restore(&mut self, apps: &mut [crate::model::App], pins: usize) {
        if self.0.is_empty() {
            return;
        }
        let start = pins.min(apps.len());
        let running = &mut apps[start..];
        self.0.retain(|p| running.iter().any(|a| a.path == *p));
        running.sort_by_key(|a| {
            self.0
                .iter()
                .position(|p| p == &a.path)
                .unwrap_or(usize::MAX)
        });
    }
    pub fn reorder(
        &mut self,
        apps: &mut [crate::model::App],
        pins: usize,
        from: usize,
        boundary: usize,
    ) {
        if from < pins || from >= apps.len() {
            return;
        }
        let to = boundary
            .saturating_sub(usize::from(from < boundary))
            .clamp(pins, apps.len() - 1);
        if from == to {
            return;
        }
        if from < to {
            apps[from..=to].rotate_left(1);
        } else {
            apps[to..=from].rotate_right(1);
        }
        self.0 = apps[pins..].iter().map(|a| a.path.clone()).collect();
    }
}

#[test]
fn running_only_moves_survive_scans_but_not_quits() {
    use crate::model::App;
    let [a, b, c, d] = ["/A.app", "/B.app", "/C.app", "/D.app"].map(App::from_path);
    let mut list = vec![a.clone(), b.clone(), c.clone(), d.clone()];
    let mut order = RunningOrder::default();
    order.reorder(&mut list, 2, 3, 2);
    assert_eq!(list, [a.clone(), b.clone(), d.clone(), c.clone()]);
    list.swap(2, 3);
    order.restore(&mut list, 2);
    assert_eq!(list[2], d);
    list.remove(2);
    order.restore(&mut list, 2);
    list.push(d.clone());
    order.restore(&mut list, 2);
    assert_eq!(list, [a, b, c, d]);
}
