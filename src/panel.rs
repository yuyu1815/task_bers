mod accessibility;
use crate::{
    Event, Pointer, dispatch,
    mac::{Id, ns, rect},
    paint::{self, Scene},
    preferences::Input as PrefInput,
};
pub(crate) use accessibility::Node;
use objc2::{
    DefinedClass, MainThreadOnly, class, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyObject, Sel},
    sel,
};
use objc2_app_kit::{NSEvent, NSPanel, NSView, NSWindowCollectionBehavior as Behavior};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};
use tenbar::layout::{Rect, r};

struct Surface {
    preferences: bool,
    popup: bool,
    child: bool,
    scene: RefCell<Scene>,
    ax: accessibility::Tree,
    translucent: Cell<bool>,
    grip: Cell<[Option<Rect>; 2]>,
}
define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind=MainThreadOnly]
    #[ivars=Surface]
    struct Canvas;
    impl Canvas {
        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> Option<Id> {
            self.ivars().ax.children().or_else(|| unsafe { msg_send![super(self), accessibilityChildren] })
        }
        #[unsafe(method(isAccessibilityElement))]
        fn accessible(&self) -> bool {
            self.ivars().ax.children().is_some() || unsafe { msg_send![super(self), isAccessibilityElement] }
        }
        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Option<Retained<NSString>> {
            if self.ivars().ax.children().is_some() {
                Some(ns("AXGroup"))
            } else {
                unsafe { msg_send![super(self), accessibilityRole] }
            }
        }
        #[unsafe(method_id(accessibilityFocusedUIElement))]
        fn focused(&self) -> Option<Id> {
            self.ivars().ax.focused().or_else(|| unsafe { msg_send![super(self), accessibilityFocusedUIElement] })
        }
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool{true}
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            for (axis, handle) in self.ivars().grip.get().into_iter().enumerate() {
                let Some(b) = handle else { continue };
                unsafe {
                    let cursor: Id = if axis==0 {
                        msg_send![class!(NSCursor),resizeLeftRightCursor]
                    } else {
                        msg_send![class!(NSCursor),resizeUpDownCursor]
                    };
                    let _:()=msg_send![self,addCursorRect:rect(b),cursor:&*cursor];
                }
            }
        }
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self)->bool{true}
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_event:&NSEvent)->bool{true}
        #[unsafe(method(drawRect:))]
        fn draw(&self,_dirty:NSRect){self.ivars().scene.borrow().draw(self.ivars().translucent.get())}
        #[unsafe(method(draggingEntered:))]
        fn enter_drop(&self,info:&AnyObject)->usize{usize::from(dropped_app(info).is_some())}
        #[unsafe(method(performDragOperation:))]
        fn accept_drop(&self,info:&AnyObject)->bool{
            if let Some(path)=dropped_app(info){dispatch(Event::DropApp(path));true}else{false}
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self,e:&NSEvent){
            if self.ivars().preferences {
                let p=e.locationInWindow();
                let size=self.bounds().size;
                if p.y>=size.height-32. && p.x>48. && p.x<size.width-138. {
                    if e.clickCount()==2 { dispatch(Event::Preferences(PrefInput::Zoom)) }
                    else { unsafe {
                        dispatch(Event::Preferences(PrefInput::WindowGesture));
                        let win:Id=msg_send![self,window];
                        let _:()=msg_send![&*win,performWindowDragWithEvent:e];
                    } }
                    return;
                }
            }
            self.pointer(e,Pointer::Down);
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self,e:&NSEvent) {
            if self.ivars().preferences {
                let p: NSPoint = unsafe { msg_send![self,convertPoint:e.locationInWindow(), fromView:std::ptr::null::<AnyObject>()] };
                dispatch(Event::Preferences(PrefInput::Move(p.x,p.y)))
            }
        }
        #[unsafe(method(preferenceFocus:))]
        fn preference_focus(&self,_note:&AnyObject){ dispatch(Event::Preferences(PrefInput::Focus)) }
        #[unsafe(method(preferenceBlur:))]
        fn preference_blur(&self,_note:&AnyObject){ dispatch(Event::Preferences(PrefInput::Blur)) }
        #[unsafe(method(preferenceSizeChanged:))]
        fn resize(&self,_note:&AnyObject){ dispatch(Event::Preferences(PrefInput::Resize)) }
        #[unsafe(method(preferenceWillResize:))]
        fn live_resize(&self,_note:&AnyObject){ dispatch(Event::Preferences(PrefInput::WindowGesture)) }
        #[unsafe(method(mouseUp:))]
        fn up(&self,e:&NSEvent){ self.pointer(e,Pointer::Up); }
        #[unsafe(method(mouseDragged:))]
        fn drag(&self,e:&NSEvent){ self.pointer(e,Pointer::Drag); }
        #[unsafe(method(rightMouseDown:))]
        fn right(&self,e:&NSEvent){self.pointer(e,Pointer::Right);}
        #[unsafe(method(otherMouseDown:))]
        fn middle(&self,e:&NSEvent){
            if e.buttonNumber()==2{ self.pointer(e,Pointer::Middle); }
        }
        #[unsafe(method(scrollWheel:))]
        fn wheel(&self,e:&NSEvent){
            let dy=e.scrollingDeltaY();
            if dy!=0. {
                let delta=if self.ivars().preferences && !e.hasPreciseScrollingDeltas(){dy*18.}else{dy};
                self.pointer(e,Pointer::Wheel(delta));
            }
        }
        #[unsafe(method(keyDown:))]
        fn key(&self,e:&NSEvent){
            let mods=e.modifierFlags().bits() & 0x1e0000;
            let code=if e.keyCode()==48 && mods & (1<<17)!=0 {tenbar::launcher::BACK_TAB}else{e.keyCode()};
            if self.ivars().preferences {
                // Holding Enter/Space while a setup button changes must not
                // also open Settings or trigger the following permission.
                if matches!(code,36|76|49) && e.isARepeat() && self.ivars().ax.children().is_some() {
                    return;
                }
                dispatch(Event::Preferences(PrefInput::Key(code)))
            } else if !self.ivars().popup && matches!(code,36|76) && mods == (1<<20 | 1<<19) {
                // Local to a focused bar. Never register another global hotkey.
                dispatch(Event::TaskbarSettings)
            } else {
                dispatch(Event::Input(code))
            }
        }
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self,_notice:&AnyObject){
            if self.ivars().preferences {dispatch(Event::Preferences(PrefInput::Text))}
            else {dispatch(Event::Text)}
        }
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self,field:&AnyObject,view:&AnyObject,cmd:Sel)->bool {
            // Never intercept the input method's candidate selection.
            if unsafe {msg_send![view,hasMarkedText]} { return false.into(); }
            let code=if cmd==sel!(insertNewline:){36}else if cmd==sel!(cancelOperation:){53}
             else if cmd==sel!(moveDown:){125}else if cmd==sel!(moveUp:){126}
             else if cmd==sel!(insertTab:){48}
             else if cmd==sel!(insertBacktab:){tenbar::launcher::BACK_TAB}
             else if cmd==sel!(moveLeft:) || cmd==sel!(moveRight:){
                let text:Retained<NSString> = unsafe{ msg_send![field,stringValue] };
                if !text.is_empty() { return false.into(); }
                if cmd==sel!(moveLeft:){123}else{124}
             }else{return false.into()};
            if self.ivars().preferences { dispatch(Event::Preferences(PrefInput::FieldKey(code))); }
            else { dispatch(Event::Input(code)); }
            true
        }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self,_event:&NSEvent){if !self.ivars().preferences {dispatch(Event::Tick)}}
        #[unsafe(method(mouseExited:))]
        fn exited(&self,_event:&NSEvent){
            if self.ivars().preferences {dispatch(Event::Preferences(PrefInput::Move(-1.,-1.)))}
            else {dispatch(Event::Tick)}
        }
        #[unsafe(method(onLeave:))]
        fn leave(&self,_note:&AnyObject){dispatch(Event::Outside)}
        #[unsafe(method(onWorkspace:))]
        fn workspace_changed(&self,note:&AnyObject){
            let name: Retained<NSString> = unsafe { msg_send![note, name] };
            dispatch(Event::Workspace { woke: *name == *ns("NSWorkspaceDidWakeNotification") })
        }
        #[unsafe(method(onScreens:))]
        fn screens_changed(&self,_note:&AnyObject){dispatch(Event::Screens)}
        #[unsafe(method(onExit:))]
        fn exit(&self,_note:&AnyObject){
            // A quit requested through the app already restored these windows
            // before asking AppKit to terminate. Only handle external quits here.
            crate::STATE.with(|state| {
                if let Ok(mut state) = state.try_borrow_mut()
                    && let Some(bar) = state.as_mut()
                {
                    bar.restore_windows()
                }
            });
        }
        #[unsafe(method(onTimer:))]
        fn on_timer(&self,_timer:&AnyObject){dispatch(Event::Tick)}
    }
);
fn dropped_app(info: &AnyObject) -> Option<String> {
    unsafe {
        let board: Id = msg_send![info, draggingPasteboard];
        let url: Option<Id> = msg_send![class!(NSURL),URLFromPasteboard:&*board];
        let file = url?;
        let local: bool = msg_send![&*file, isFileURL];
        if !local {
            return None;
        }
        let path: Retained<NSString> = msg_send![&*file, path];
        let path = path.to_string();
        let app = std::path::Path::new(&path);
        (app.is_absolute() && path.ends_with(".app") && app.join("Contents/Info.plist").is_file())
            .then_some(path)
    }
}
impl Canvas {
    fn pointer(&self, e: &NSEvent, kind: Pointer) {
        unsafe {
            let p: NSPoint = msg_send![self,convertPoint:e.locationInWindow(), fromView:std::ptr::null::<AnyObject>()];
            if self.ivars().preferences {
                dispatch(Event::Preferences(PrefInput::Mouse(p.x, p.y, kind)));
                return;
            }
            if self.ivars().child {
                dispatch(Event::Submenu(p.x, p.y, kind));
                return;
            }
            dispatch(Event::Mouse(
                self.ivars().popup,
                p.x,
                p.y,
                kind,
                e.modifierFlags().bits(),
            ))
        }
    }
}
define_class!(
    #[unsafe(super(NSPanel))]
    #[thread_kind=MainThreadOnly]
    struct Sheet;
    impl Sheet {
        #[unsafe(method(canBecomeKeyWindow))]
        fn key(&self)->bool{true}
        #[unsafe(method(performKeyEquivalent:))]
        fn shortcut(&self,e:&NSEvent)->bool{
            let mods=e.modifierFlags().bits() & 0x1e0000;
            if mods==1<<20 && matches!(e.keyCode(),3|13)
                && unsafe {msg_send![self,acceptsMouseMovedEvents]} {
                dispatch(Event::Preferences(if e.keyCode()==3 {PrefInput::Search} else {PrefInput::Close}));
                true
            } else if e.keyCode()==53 && mods==1<<18 {
                dispatch(Event::Key(crate::keys::Key::Start));
                true
            } else if mods==1<<20 && matches!(e.keyCode(),0|6|7|8|9) {
                let cmd=match e.keyCode(){
                    0=>sel!(selectAll:),6=>sel!(undo:),7=>sel!(cut:),8=>sel!(copy:),_=>sel!(paste:)
                };
                unsafe {
                    let responder:Option<Id>=msg_send![self,firstResponder];
                    responder.is_some_and(|obj|msg_send![&*obj,tryToPerform:cmd,with:self])
                }
            }else{unsafe{msg_send![super(self),performKeyEquivalent:e]}}
        }
        #[unsafe(method(canBecomeMainWindow))]
        fn main(&self)->bool{false}
    }
);
pub struct Panel {
    win: Retained<Sheet>,
    view: Retained<Canvas>,
    field: Id,
    pub frame: Rect,
    material: Option<Id>,
    appearance: Option<(bool, bool)>,
}
impl Panel {
    pub fn new(popup: bool) -> Self {
        Self::create(popup, false, false)
    }
    /// A passive surface beneath both the bar and its thumbnails. Never
    /// make this window key, and let clicks pass through to the desktop.
    pub fn preview_layer() -> Self {
        let panel = Self::create(true, false, false);
        unsafe {
            let _: () = msg_send![&*panel.win,setLevel:24isize];
            let _: () = msg_send![&*panel.win,setHasShadow:false];
            let _: () = msg_send![&*panel.win,setIgnoresMouseEvents:true];
            let _: () = msg_send![&*panel.win,setOpaque:false];
            let clear: Id = msg_send![class!(NSColor), clearColor];
            let _: () = msg_send![&*panel.win,setBackgroundColor:&*clear];
            panel.view.ivars().translucent.set(true);
        }
        panel
    }
    pub fn child() -> Self {
        Self::create(true, true, false)
    }
    pub fn preferences() -> Self {
        Self::create(true, false, true)
    }
    fn create(popup: bool, child: bool, preferences: bool) -> Self {
        let mtm = MainThreadMarker::new().unwrap();
        let frame = r(0., 0., 120., 40.);
        unsafe {
            let win: Retained<Sheet> = msg_send![Sheet::alloc(mtm),initWithContentRect:rect(frame),styleMask:if preferences {128usize|8|4} else {128usize},backing:2usize,defer:false];
            let _: () = msg_send![&*win,setReleasedWhenClosed:false];
            let _: () = msg_send![&*win,setAnimationBehavior:2isize];
            let _: () = msg_send![&*win,setHidesOnDeactivate:false];
            let _: () = msg_send![&*win,setBecomesKeyOnlyIfNeeded:!preferences];
            let _: () = msg_send![&*win,setLevel:if preferences{0isize}else if child{27isize}else if popup{26isize}else{25isize}];
            // Keep the taskbar, preview, root menu and its children in
            // the same full-screen Space / Stage Manager set as the app.
            let overlay = Behavior::CanJoinAllApplications | Behavior::FullScreenAuxiliary;
            win.setCollectionBehavior(if preferences {
                Behavior::MoveToActiveSpace | overlay
            } else {
                Behavior::CanJoinAllSpaces | Behavior::Stationary | Behavior::IgnoresCycle | overlay
            });
            let _: () = msg_send![&*win,setHasShadow:popup];
            let _: () = msg_send![&*win,setOpaque:true];
            let _: () = msg_send![&*win,setBackgroundColor:&*paint::color(0x222222)];
            let _: () = msg_send![&*win,setTitle:&*ns(if preferences {"TenBar 設定"}else if popup {"TenBar Menu"}else{"TenBar"})];
            let view: Retained<Canvas> = msg_send![super(Canvas::alloc(mtm).set_ivars(Surface{preferences,popup,child,scene:RefCell::default(),ax:Default::default(),translucent:Cell::new(false),grip:Cell::new([None,None])})),initWithFrame:rect(frame)];
            let _: () = msg_send![&*win,setContentView:&*view];
            // Wake immediately on entry. No global mouse-move monitor.
            let raw: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
            let area: Id = msg_send![raw,initWithRect:NSRect::default(),options:if preferences{0x283usize}else{0x281usize},owner:&*view,userInfo:std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&*view,addTrackingArea:&*area];
            if preferences {
                let _: () = msg_send![&*win,setAcceptsMouseMovedEvents:true];
                let _: () = msg_send![&*win,setMinSize:NSSize::new(540.,400.)];
                let center: Id = msg_send![class!(NSNotificationCenter), defaultCenter];
                let _: () = msg_send![&*center,addObserver:&*view,selector:sel!(preferenceFocus:),name:&*ns("NSWindowDidBecomeKeyNotification"),object:&*win];
                let _: () = msg_send![&*center,addObserver:&*view,selector:sel!(preferenceBlur:),name:&*ns("NSWindowDidResignKeyNotification"),object:&*win];
                let _: () = msg_send![&*center,addObserver:&*view,selector:sel!(preferenceSizeChanged:),name:&*ns("NSWindowDidResizeNotification"),object:&*win];
                let _: () = msg_send![&*center,addObserver:&*view,selector:sel!(preferenceWillResize:),name:&*ns("NSWindowWillStartLiveResizeNotification"),object:&*win];
            }
            if !popup {
                let _: () = msg_send![&*win,setMovable:false];
                let types: Id = msg_send![class!(NSArray),arrayWithObject:&*ns("public.file-url")];
                let _: () = msg_send![&*view,registerForDraggedTypes:&*types];
            }
            let field = {
                let raw: Allocated<AnyObject> = msg_send![class!(NSTextField), alloc];
                let field: Id = msg_send![raw,initWithFrame:rect(r(0.,0.,100.,25.))];
                let _: () = msg_send![&*field,setHidden:true];
                let _: () = msg_send![&*field,setBordered:false];
                let _: () = msg_send![&*field,setDrawsBackground:false];
                let _: () = msg_send![&*field,setFocusRingType:1usize];
                let _: () = msg_send![&*field,setUsesSingleLineMode:true];
                let _: () = msg_send![&*field,setFont:&*paint::font(14.,false)];
                let _: () = msg_send![&*field,setTextColor:&*paint::color(0x151515)];
                let _: () = msg_send![&*field,setAccessibilityLabel:&*ns(if preferences{"設定の検索"}else{"ここに入力して検索"})];
                if preferences {
                    let _: () = msg_send![&*field,setPlaceholderString:&*ns("設定の検索")];
                }
                let appearance: Id =
                    msg_send![class!(NSAppearance),appearanceNamed:&*ns("NSAppearanceNameAqua")];
                let _: () = msg_send![&*field,setAppearance:&*appearance];
                let _: () = msg_send![&*field,setDelegate:&*view];
                let _: () = msg_send![&*view,addSubview:&*field];
                field
            };
            Self {
                win,
                view,
                field,
                frame,
                material: None,
                appearance: None,
            }
        }
    }
    /// Ask WindowServer to blend the desktop. This uses no screen capture.
    pub fn material(&mut self, light: bool, enabled: bool) {
        unsafe {
            let reduce: bool = msg_send![
                &*crate::mac::workspace(),
                accessibilityDisplayShouldReduceTransparency
            ];
            let enabled = enabled && !reduce;
            if self.appearance == Some((light, enabled)) {
                return;
            }
            self.appearance = Some((light, enabled));
            if enabled && self.material.is_none() {
                let raw: Allocated<AnyObject> = msg_send![class!(NSVisualEffectView), alloc];
                let effect: Id = msg_send![raw,initWithFrame:self.view.bounds()];
                let _: () = msg_send![&*effect,setBlendingMode:0isize];
                let _: () = msg_send![&*effect,setMaterial:5isize];
                let _: () = msg_send![&*self.win,setContentView:&*effect];
                let _: () = msg_send![&*self.view,setAutoresizingMask:18usize];
                let _: () = msg_send![&*effect,addSubview:&*self.view];
                self.material = Some(effect);
            }
            if let Some(effect) = &self.material {
                let appearance: Id = msg_send![class!(NSAppearance),appearanceNamed:&*ns(if light {"NSAppearanceNameAqua"}else{"NSAppearanceNameDarkAqua"})];
                let _: () = msg_send![&**effect,setAppearance:&*appearance];
                let _: () = msg_send![&**effect,setState:if enabled {1isize}else{2isize}];
            }
            let _: () = msg_send![&*self.win,setOpaque:!enabled];
            let clear: Id = msg_send![class!(NSColor), clearColor];
            let _: () = msg_send![&*self.win,setBackgroundColor:&*clear];
            self.view.ivars().translucent.set(enabled);
            self.view.setNeedsDisplay(true);
        }
    }
    pub fn animate(&self, edge: tenbar::model::Edge, distance: f64) {
        use tenbar::model::Edge;
        unsafe {
            let reduce: bool = msg_send![
                &*crate::mac::workspace(),
                accessibilityDisplayShouldReduceMotion
            ];
            if reduce {
                return;
            }
            let _: () = msg_send![&*self.view,setWantsLayer:true];
            let Some(layer): Option<Id> = ({ msg_send![&*self.view, layer] }) else {
                return;
            };
            let axis = if edge.vertical() {
                "transform.translation.x"
            } else {
                "transform.translation.y"
            };
            let delta = if matches!(edge, Edge::Top | Edge::Left) {
                -distance
            } else {
                distance
            };
            let ease: Id =
                msg_send![class!(CAMediaTimingFunction),functionWithName:&*ns("easeOut")];
            for (key, start, end) in [(axis, delta, 0.), ("opacity", 0.30, 1.)] {
                let anim: Id = msg_send![class!(CABasicAnimation),animationWithKeyPath:&*ns(key)];
                let a: Id = msg_send![class!(NSNumber),numberWithDouble:start];
                let b: Id = msg_send![class!(NSNumber),numberWithDouble:end];
                let _: () = msg_send![&*anim,setFromValue:&*a];
                let _: () = msg_send![&*anim,setToValue:&*b];
                let _: () = msg_send![&*anim,setDuration:if distance>10. {0.155f64}else{0.095f64}];
                let _: () = msg_send![&*anim,setTimingFunction:&*ease];
                let _: () = msg_send![&*layer,addAnimation:&*anim,forKey:&*ns(key)];
            }
        }
    }
    pub fn grips(&self, state: [Option<Rect>; 2]) {
        if self.view.ivars().grip.replace(state) != state {
            unsafe {
                let _: () = msg_send![&*self.win,invalidateCursorRectsForView:&*self.view];
            }
        }
    }
    pub fn set(&mut self, frame: Rect) {
        if self.frame != frame {
            self.frame = frame;
            unsafe {
                let _: () = msg_send![&*self.win,setFrame:rect(frame),display:false];
            }
        }
    }
    pub fn update(&self, scene: Scene) {
        self.view.ivars().scene.replace(scene);
        self.view.setNeedsDisplay(true);
    }
    pub fn show(&self, focus: bool) {
        unsafe {
            if focus {
                if self.view.ivars().preferences && self.win.isMiniaturized() {
                    let _: () = msg_send![&*self.win,deminiaturize:std::ptr::null::<AnyObject>()];
                }
                let _: () =
                    msg_send![&*self.win,makeKeyAndOrderFront:std::ptr::null::<AnyObject>()];
                if !self.key() {
                    let _: () = msg_send![&*self.win, orderFrontRegardless];
                }
                let _: bool = msg_send![&*self.win,makeFirstResponder:&*self.view];
            } else {
                let _: () = msg_send![&*self.win, orderFrontRegardless];
            }
        }
    }
    /// Keep a single field editor through the Start -> Search transition.
    /// Moving the field preserves marked text and the input method's selection.
    pub fn edit(&self, frame: Rect, fresh: bool) {
        unsafe {
            let _: () = msg_send![&*self.field,setFrame:rect(frame)];
            if fresh {
                let _: () =
                    msg_send![&*self.field,setAccessibilityLabel:&*ns("ここに入力して検索")];
                let _: () = msg_send![&*self.field,setStringValue:&*ns("")];
                let _: () = msg_send![&*self.field,setHidden:false];
            }
            let editor: Option<Id> = msg_send![&*self.field, currentEditor];
            if fresh || !self.key() || editor.is_none() {
                let _: () =
                    msg_send![&*self.win,makeKeyAndOrderFront:std::ptr::null::<AnyObject>()];
                let _: bool = msg_send![&*self.win,makeFirstResponder:&*self.field];
            }
        }
    }
    pub fn edit_title(&self, frame: Rect, title: &str) {
        self.edit(frame, true);
        self.select_title(title);
    }
    fn select_title(&self, title: &str) {
        unsafe {
            let _: () = msg_send![&*self.field,setAccessibilityLabel:&*ns("タイル グループの名前")];
            let _: () = msg_send![&*self.field,setStringValue:&*ns(title)];
            let _: () = msg_send![&*self.field,selectText:std::ptr::null::<AnyObject>()];
        }
    }
    pub fn finish_editing(&self) {
        unsafe {
            let _: bool = msg_send![&*self.win,makeFirstResponder:&*self.view];
            let _: () = msg_send![&*self.field,setHidden:true];
            let _: () = msg_send![&*self.field,setStringValue:&*ns("")];
            if self.key() && !self.view.ivars().popup {
                // Return keyboard focus to the previous application without activating TenBar.
                let _: () = msg_send![&*self.win,orderOut:std::ptr::null::<AnyObject>()];
                let _: () = msg_send![&*self.win, orderFrontRegardless];
            }
        }
    }
    pub fn field_frame(&self, frame: Option<Rect>) {
        unsafe {
            if let Some(b) = frame {
                let _: () = msg_send![&*self.field,setFrame:rect(b)];
            }
            let _: () = msg_send![&*self.field,setHidden:frame.is_none()];
        }
    }
    pub fn filter_focus(&self, editing: bool) {
        unsafe {
            if editing {
                let _: bool = msg_send![&*self.win,makeFirstResponder:&*self.field];
            } else {
                let _: bool = msg_send![&*self.win,makeFirstResponder:&*self.view];
            }
        }
    }
    #[cfg(debug_assertions)]
    pub fn test_filter(&self, s: &str) {
        unsafe {
            let _: () = msg_send![&*self.field,setStringValue:&*ns(s)];
        }
    }
    pub fn clear_filter(&self) {
        unsafe {
            let _: () = msg_send![&*self.field,setStringValue:&*ns("")];
        }
    }
    pub fn refresh_frame(&mut self) {
        self.frame = crate::mac::bounds(self.win.frame());
    }
    pub fn minimize(&self) {
        unsafe {
            let _: () = msg_send![&*self.win,miniaturize:std::ptr::null::<AnyObject>()];
        }
    }
    pub fn text(&self) -> String {
        unsafe {
            let text: Retained<NSString> = msg_send![&*self.field, stringValue];
            text.to_string()
        }
    }
    pub fn fullscreen_strip(&self, transparent: bool) {
        unsafe {
            let _: () = msg_send![&*self.win,setAlphaValue:if transparent {0.0f64}else{1.0f64}];
            let _: () = msg_send![&*self.win,setIgnoresMouseEvents:transparent];
        }
    }
    pub fn tooltip(&self, name: Option<&str>) {
        unsafe {
            let text = name.map(ns);
            let _: () = msg_send![&*self.view,setToolTip:text.as_deref()];
        }
    }
    pub fn hide(&self) {
        if self.view.ivars().preferences {
            self.accessibility(&[], None);
        }
        self.view.ivars().scene.replace(Scene::default());
        unsafe {
            let _: () = msg_send![&*self.win,orderOut:std::ptr::null::<AnyObject>()];
        }
    }
    pub fn key(&self) -> bool {
        self.win.isKeyWindow()
    }
    pub fn observe(&self) {
        unsafe {
            let app_center: Id = msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![&*app_center,addObserver:&*self.view,selector:sel!(onScreens:),name:objc2_app_kit::NSApplicationDidChangeScreenParametersNotification,object:std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&*app_center,addObserver:&*self.view,selector:sel!(onExit:),name:&*ns("NSApplicationWillTerminateNotification"),object:std::ptr::null::<AnyObject>()];
            let center: Id = msg_send![&*crate::mac::workspace(), notificationCenter];
            for event in [
                "NSWorkspaceActiveSpaceDidChangeNotification",
                "NSWorkspaceSessionDidResignActiveNotification",
                "NSWorkspaceWillSleepNotification",
            ] {
                let _: () = msg_send![&*center,addObserver:&*self.view,selector:sel!(onLeave:),name:&*ns(event),object:std::ptr::null::<AnyObject>()];
            }
            for event in [
                "LaunchApplication",
                "TerminateApplication",
                "HideApplication",
                "UnhideApplication",
                "ActivateApplication",
                "Wake",
            ] {
                let name = ns(&format!("NSWorkspaceDid{event}Notification"));
                let _: () = msg_send![&*center,addObserver:&*self.view,selector:sel!(onWorkspace:),name:&*name,object:std::ptr::null::<AnyObject>()];
            }
        }
    }
    pub fn timer(&self) -> Id {
        unsafe {
            let timer: Id = msg_send![class!(NSTimer),scheduledTimerWithTimeInterval:0.04f64,target:&*self.view,selector:sel!(onTimer:),userInfo:std::ptr::null::<AnyObject>(),repeats:true];
            let _: () = msg_send![&*timer,setTolerance:0.008f64];
            timer
        }
    }
    #[cfg(debug_assertions)]
    pub fn test_level(&self) {
        unsafe {
            let _: () = msg_send![&*self.win,setLevel:0isize];
            let _: () = msg_send![&*self.win, display];
        }
    }
    #[cfg(debug_assertions)]
    pub fn number(&self) -> u32 {
        self.win.windowNumber() as u32
    }
    /// Drive an AppKit field editor directly. The window is never ordered
    /// on screen and no synthetic keystrokes leave this process.
    #[cfg(debug_assertions)]
    pub fn check_tile_editor(&self) {
        use objc2_foundation::NSRange;
        self.field_frame(Some(r(5., 6., 223., 24.)));
        self.filter_focus(true);
        self.select_title("仕事効率化");
        unsafe {
            let editor: Option<Id> = msg_send![&*self.field, currentEditor];
            let editor = editor.expect("off-screen text editor");
            let selected: NSRange = msg_send![&*editor, selectedRange];
            assert_eq!(selected.length, 5);
            let _: () = msg_send![&*editor,insertText:&*ns("創作ツール"),replacementRange:selected];
            assert_eq!(self.text(), "創作ツール");
            let handled: bool = msg_send![&*self.view,control:&*self.field,textView:&*editor,doCommandBySelector:sel!(insertNewline:)];
            assert!(handled);
        }
        self.finish_editing();
    }
    /// Exercise the actual delegate through the Objective-C runtime with
    /// an in-memory editor. No event is posted to the user's applications.
    #[cfg(debug_assertions)]
    pub fn check_editor(&self) {
        use objc2_foundation::NSRange;
        unsafe {
            let editor: Id = msg_send![class!(NSTextView), new];
            let handles = |cmd: Sel| -> bool {
                msg_send![&*self.view,control:&*self.field,textView:&*editor,doCommandBySelector:cmd]
            };
            assert!(handles(sel!(moveRight:)));
            assert!(handles(sel!(insertBacktab:)));
            let _: () = msg_send![&*self.field,setStringValue:&*ns("電卓")];
            assert!(!handles(sel!(moveLeft:)));
            assert!(handles(sel!(moveDown:)));
            let _: () = msg_send![&*editor,setMarkedText:&*ns("でんたく"),selectedRange:NSRange::new(4,0),replacementRange:NSRange::new(isize::MAX as usize,0)];
            for cmd in [
                sel!(moveDown:),
                sel!(insertNewline:),
                sel!(cancelOperation:),
            ] {
                assert!(!handles(cmd));
            }
            let _: () = msg_send![&*self.field,setStringValue:&*ns("")];
        }
    }
    #[cfg(debug_assertions)]
    fn bitmap(&self) -> Id {
        unsafe {
            let a = self.view.bounds();
            assert_eq!(a.size.width, self.frame.w);
            assert_eq!(a.size.height, self.frame.h);
            let rep: Id = msg_send![&*self.view,bitmapImageRepForCachingDisplayInRect:a];
            let _: () = msg_send![&*self.view,cacheDisplayInRect:a,toBitmapImageRep:&*rep];
            rep
        }
    }
    /// Render only our off-screen view, with no access to the desktop.
    #[cfg(debug_assertions)]
    pub fn illustration(&self) -> Id {
        unsafe {
            let raw: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
            let image: Id = msg_send![raw,initWithSize:self.view.bounds().size];
            let _: () = msg_send![&*image,addRepresentation:&*self.bitmap()];
            image
        }
    }
    #[cfg(debug_assertions)]
    pub fn snapshot(&self, file: &str) {
        unsafe {
            let rep = self.bitmap();
            // Don't ship a machine-specific display profile in the guide.
            let srgb: Id = msg_send![class!(NSColorSpace), sRGBColorSpace];
            let standard: Option<Id> = msg_send![&*rep,bitmapImageRepByConvertingToColorSpace:&*srgb,renderingIntent:0isize];
            let rep = standard.expect("convert guide image to sRGB");
            let props: Id = msg_send![class!(NSDictionary), dictionary];
            let data: Id = msg_send![&*rep,representationUsingType:4usize,properties:&*props];
            let ok: bool = msg_send![&*data,writeToFile:&*ns(file),atomically:true];
            assert!(ok);
        }
    }
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}
