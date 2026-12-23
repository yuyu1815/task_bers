//! AppKit retains the parent weakly. The Canvas owns its current generation
//! of virtual children and reuses it while only hover/focus changes.
use super::*;
use crate::preferences::Target;
use objc2_app_kit::NSAccessibilityElement;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSAccessibilityAnnouncementRequestedNotification: *const NSString;
    static NSAccessibilityAnnouncementKey: *const NSString;
    static NSAccessibilityPriorityKey: *const NSString;
    static NSAccessibilityLayoutChangedNotification: *const NSString;
    static NSAccessibilityFocusedUIElementChangedNotification: *const NSString;
    fn NSAccessibilityPostNotification(object: &AnyObject, name: *const NSString);
    fn NSAccessibilityPostNotificationWithUserInfo(
        object: &AnyObject,
        name: *const NSString,
        info: &AnyObject,
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Button,
    Switch(bool),
    Heading,
    Text,
    Scroll(f64),
}
impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Button => "AXButton",
            Self::Switch(_) => "AXCheckBox",
            // The native heading role first ships with macOS 26.
            Self::Heading
                if objc2_foundation::NSProcessInfo::processInfo()
                    .operatingSystemVersion()
                    .majorVersion
                    >= 26 =>
            {
                "AXHeading"
            }
            Self::Heading => "AXStaticText",
            Self::Text => "AXStaticText",
            Self::Scroll(_) => "AXScrollBar",
        }
    }
}
#[derive(Clone, PartialEq)]
pub(crate) struct Node {
    pub target: Option<Target>,
    pub label: String,
    pub frame: Rect,
    role: Role,
}
impl Node {
    pub fn button(target: Target, label: &str, frame: Rect) -> Self {
        Self {
            target: Some(target),
            label: label.into(),
            frame,
            role: Role::Button,
        }
    }
    pub fn switch(target: Target, label: &str, frame: Rect, on: bool) -> Self {
        Self {
            role: Role::Switch(on),
            ..Self::button(target, label, frame)
        }
    }
    pub fn scroll(frame: Rect, value: f64) -> Self {
        Self {
            role: Role::Scroll(value),
            ..Self::button(Target::Scroll, "スクロール", frame)
        }
    }
    pub fn text(label: &str, frame: Rect) -> Self {
        Self {
            target: None,
            label: label.into(),
            frame,
            role: Role::Text,
        }
    }
    pub fn heading(label: &str, frame: Rect) -> Self {
        Self {
            role: Role::Heading,
            ..Self::text(label, frame)
        }
    }
}

struct Element {
    node: Node,
    generation: u64,
}
define_class!(
    #[unsafe(super(NSAccessibilityElement))]
    #[thread_kind=MainThreadOnly]
    #[ivars=Element]
    struct SetupElement;
    impl SetupElement {
        #[unsafe(method(accessibilityFrame))]
        fn frame(&self) -> NSRect {
            // Resolve on demand so dragging the window between displays doesn't
            // leave VoiceOver pointing at its previous location.
            unsafe {
                let parent: Option<Id> = msg_send![self, accessibilityParent];
                let Some(view) = parent else { return NSRect::default() };
                let window: Option<Id> = msg_send![&*view, window];
                let Some(window) = window else { return NSRect::default() };
                let local: NSRect = msg_send![&*view, convertRect:rect(self.ivars().node.frame), toView:std::ptr::null::<AnyObject>()];
                msg_send![&*window, convertRectToScreen:local]
            }
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            let entry = self.ivars();
            let Some(target) = entry.node.target else { return false.into() };
            if target == Target::Scroll {
                return false.into();
            }
            dispatch(Event::Preferences(PrefInput::Press(target, entry.generation)));
            true
        }

        #[unsafe(method(isAccessibilitySelectorAllowed:))]
        fn allowed(&self, selector: Sel) -> bool {
            let role = self.ivars().node.role;
            if selector == sel!(accessibilityPerformPress) {
                matches!(role, Role::Button | Role::Switch(_))
            } else if selector == sel!(accessibilityPerformIncrement)
                || selector == sel!(accessibilityPerformDecrement) {
                matches!(role, Role::Scroll(_))
            } else {
                unsafe { msg_send![super(self), isAccessibilitySelectorAllowed:selector] }
            }
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn increment(&self) -> bool { self.scroll(1.) }
        #[unsafe(method(accessibilityPerformDecrement))]
        fn decrement(&self) -> bool { self.scroll(-1.) }
    }
);

impl SetupElement {
    fn scroll(&self, direction: f64) -> bool {
        if self.ivars().node.target != Some(Target::Scroll) {
            return false;
        }
        dispatch(Event::Preferences(PrefInput::Scroll(
            direction,
            self.ivars().generation,
        )));
        true
    }
    fn new(view: &Canvas, node: Node, generation: u64) -> Retained<Self> {
        let mtm = MainThreadMarker::new().unwrap();
        let role = node.role;
        let label = ns(&node.label);
        unsafe {
            let child: Retained<Self> = msg_send![
                super(Self::alloc(mtm).set_ivars(Element { node, generation })),
                init
            ];
            let _: () = msg_send![&*child, setAccessibilityParent:view];
            let _: () = msg_send![&*child, setAccessibilityRole:&*ns(role.name())];
            let _: () = msg_send![&*child, setAccessibilityLabel:&*label];
            let _: () = msg_send![&*child, setAccessibilityEnabled:true];
            match role {
                Role::Switch(on) => {
                    let _: () = msg_send![&*child, setAccessibilitySubrole:&*ns("AXSwitch")];
                    let n: Id = msg_send![class!(NSNumber), numberWithBool:on];
                    let _: () = msg_send![&*child, setAccessibilityValue:&*n];
                }
                Role::Heading | Role::Text => {
                    let _: () = msg_send![&*child, setAccessibilityValue:&*label];
                    if role == Role::Heading && role.name() == "AXStaticText" {
                        let _: () =
                            msg_send![&*child, setAccessibilityRoleDescription:&*ns("見出し")];
                    }
                }
                Role::Scroll(value) => {
                    let n: Id = msg_send![class!(NSNumber), numberWithDouble:value];
                    let _: () = msg_send![&*child, setAccessibilityValue:&*n];
                }
                Role::Button => (),
            }
            child
        }
    }
}

#[derive(Default)]
pub(super) struct Tree {
    nodes: RefCell<Vec<Node>>,
    children: RefCell<Option<Id>>,
    focus: Cell<Option<Target>>,
    generation: Cell<u64>,
}
impl Tree {
    pub(super) fn children(&self) -> Option<Id> {
        self.children.borrow().clone()
    }

    pub(super) fn focused(&self) -> Option<Id> {
        let target = self.focus.get()?;
        let index = self
            .nodes
            .borrow()
            .iter()
            .position(|node| node.target == Some(target))?;
        let children = self.children()?;
        unsafe { Some(msg_send![&*children, objectAtIndex:index]) }
    }
}

impl Panel {
    pub fn accessibility(&self, nodes: &[Node], focus: Option<Target>) {
        let tree = &self.view.ivars().ax;
        let changed = *tree.nodes.borrow() != nodes;
        let focused = tree.focus.replace(focus) != focus;
        if changed {
            let generation = tree.generation.get().wrapping_add(1);
            tree.generation.set(generation);
            let children = (!nodes.is_empty()).then(|| unsafe {
                let list: Id = msg_send![class!(NSMutableArray), array];
                for node in nodes {
                    let child = SetupElement::new(&self.view, node.clone(), generation);
                    let _: () = msg_send![&*list, addObject:&*child];
                }
                list
            });
            tree.nodes.replace(nodes.to_vec());
            tree.children.replace(children);
        }
        if self.key() {
            unsafe {
                if changed {
                    NSAccessibilityPostNotification(
                        &self.view,
                        NSAccessibilityLayoutChangedNotification,
                    );
                }
                if focused && let Some(child) = tree.focused() {
                    NSAccessibilityPostNotification(
                        &child,
                        NSAccessibilityFocusedUIElementChangedNotification,
                    );
                }
            }
        }
    }
    pub fn current_accessibility(&self, generation: u64) -> bool {
        self.view.ivars().ax.generation.get() == generation
    }
    pub fn announce(&self, text: &str) {
        unsafe {
            let info: Id = msg_send![class!(NSMutableDictionary), dictionary];
            let priority: Id = msg_send![class!(NSNumber), numberWithInteger:50isize];
            let _: () =
                msg_send![&*info, setObject:&*ns(text), forKey:NSAccessibilityAnnouncementKey];
            let _: () = msg_send![&*info, setObject:&*priority, forKey:NSAccessibilityPriorityKey];
            NSAccessibilityPostNotificationWithUserInfo(
                &crate::mac::app(),
                NSAccessibilityAnnouncementRequestedNotification,
                &info,
            );
        }
    }
}

#[cfg(debug_assertions)]
impl Panel {
    /// Query the Objective-C objects that VoiceOver would receive, including
    /// their actual frames, never the desktop or another application's AX tree.
    pub fn check_children(&self, nodes: &[Node], press: Option<Target>) {
        self.view.ivars().scene.borrow().check_text_widths();
        unsafe {
            let list: Id = msg_send![&*self.view, accessibilityChildren];
            let children = crate::mac::array(&list);
            assert_eq!(children.len(), nodes.len());
            let window = self.win.frame();
            for (object, expected) in children.iter().zip(nodes) {
                let exposed: bool = msg_send![&**object, isAccessibilityElement];
                assert!(exposed, "Ignored accessibility element: {}", expected.label);
                let role: Retained<NSString> = msg_send![&**object, accessibilityRole];
                let label: Retained<NSString> = msg_send![&**object, accessibilityLabel];
                let frame: NSRect = msg_send![&**object, accessibilityFrame];
                assert_eq!(role.to_string(), expected.role.name());
                assert_eq!(label.to_string(), expected.label);
                assert_eq!(
                    (frame.size.width, frame.size.height),
                    (expected.frame.w, expected.frame.h)
                );
                assert_eq!(frame.origin.x, window.origin.x + expected.frame.x);
                assert_eq!(
                    frame.origin.y,
                    window.origin.y + window.size.height - expected.frame.y - expected.frame.h
                );
                let allowed: bool = msg_send![&**object, isAccessibilitySelectorAllowed:sel!(accessibilityPerformPress)];
                assert_eq!(
                    allowed,
                    matches!(expected.role, Role::Button | Role::Switch(_))
                );
                if let Role::Switch(on) = expected.role {
                    let value: Id = msg_send![&**object, accessibilityValue];
                    let enabled: bool = msg_send![&*value, boolValue];
                    assert_eq!(enabled, on);
                }
                if press.is_some() && expected.target == press {
                    let ok: bool = msg_send![&**object, accessibilityPerformPress];
                    assert!(ok);
                }
            }
        }
    }
}
