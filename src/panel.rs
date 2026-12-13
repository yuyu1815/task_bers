use crate::{
    Event, Pointer, dispatch,
    mac::{Id, ns, rect},
    paint::{self, Scene},
};
use objc2::{
    DefinedClass, MainThreadOnly, class, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyObject, Sel},
    sel,
};
use objc2_app_kit::{NSEvent, NSPanel, NSView};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSString};
use std::cell::RefCell;
use tenbar::layout::{Rect, r};

struct Surface {
    popup: bool,
    scene: RefCell<Scene>,
}
define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind=MainThreadOnly]
    #[ivars=Surface]
    struct Canvas;
    impl Canvas {
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool{true}
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self)->bool{true}
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self,_event:&NSEvent)->bool{true}
        #[unsafe(method(drawRect:))]
        fn draw(&self,_dirty:NSRect){self.ivars().scene.borrow().draw()}
        #[unsafe(method(draggingEntered:))]
        fn enter_drop(&self,info:&AnyObject)->usize{usize::from(dropped_app(info).is_some())}
        #[unsafe(method(performDragOperation:))]
        fn accept_drop(&self,info:&AnyObject)->bool{
            if let Some(path)=dropped_app(info){dispatch(Event::DropApp(path));true}else{false}
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self,e:&NSEvent){ self.pointer(e,Pointer::Down); }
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
            if dy!=0. {self.pointer(e,Pointer::Wheel(dy));}
        }
        #[unsafe(method(keyDown:))]
        fn key(&self,e:&NSEvent){dispatch(Event::Input(e.keyCode()))}
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self,_notice:&AnyObject){dispatch(Event::Text)}
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self,_field:&AnyObject,_view:&AnyObject,cmd:Sel)->bool {
            let code=if cmd==sel!(insertNewline:){36}else if cmd==sel!(cancelOperation:){53}
             else if cmd==sel!(moveDown:){125}else if cmd==sel!(moveUp:){126}
             else if cmd==sel!(insertTab:){48}else{return false.into()};
            dispatch(Event::Input(code)); true
        }
        #[unsafe(method(onMenu:))]
        fn on_menu(&self,sender:&AnyObject){let tag:isize=unsafe{msg_send![sender,tag]};dispatch(Event::Menu(tag as usize))}
        #[unsafe(method(mouseEntered:))]
        fn entered(&self,_event:&NSEvent){dispatch(Event::Tick)}
        #[unsafe(method(mouseExited:))]
        fn exited(&self,_event:&NSEvent){dispatch(Event::Tick)}
        #[unsafe(method(onWorkspace:))]
        fn workspace_changed(&self,_note:&AnyObject){dispatch(Event::Workspace)}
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
            if e.keyCode()==53 && mods==1<<18 {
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
}
impl Panel {
    pub fn new(popup: bool) -> Self {
        let mtm = MainThreadMarker::new().unwrap();
        let frame = r(0., 0., 120., 40.);
        unsafe {
            let win: Retained<Sheet> = msg_send![Sheet::alloc(mtm),initWithContentRect:rect(frame),styleMask:128usize,backing:2usize,defer:false];
            let _: () = msg_send![&*win,setReleasedWhenClosed:false];
            let _: () = msg_send![&*win,setHidesOnDeactivate:false];
            let _: () = msg_send![&*win,setBecomesKeyOnlyIfNeeded:true];
            let _: () = msg_send![&*win,setLevel:if popup{26isize}else{25isize}];
            let _: () = msg_send![&*win,setCollectionBehavior:(1usize|16|64|256)];
            let _: () = msg_send![&*win,setHasShadow:popup];
            let _: () = msg_send![&*win,setOpaque:true];
            let _: () = msg_send![&*win,setBackgroundColor:&*paint::color(0x222222)];
            let _: () = msg_send![&*win,setTitle:&*ns(if popup {"TenBar Menu"}else{"TenBar"})];
            let view: Retained<Canvas> = msg_send![super(Canvas::alloc(mtm).set_ivars(Surface{popup,scene:RefCell::default()})),initWithFrame:rect(frame)];
            let _: () = msg_send![&*win,setContentView:&*view];
            // Wake immediately on entry. No global mouse-move monitor.
            let raw: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
            let area: Id = msg_send![raw,initWithRect:NSRect::default(),options:0x281usize,owner:&*view,userInfo:std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&*view,addTrackingArea:&*area];
            if !popup {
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
                let _: () = msg_send![&*field,setFont:&*paint::font(15.,false)];
                let _: () = msg_send![&*field,setTextColor:&*paint::color(0x151515)];
                let _: () = msg_send![&*field,setAccessibilityLabel:&*ns("ここに入力して検索")];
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
                let _: () =
                    msg_send![&*self.win,makeKeyAndOrderFront:std::ptr::null::<AnyObject>()];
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
                let _: () = msg_send![&*self.field,setStringValue:&*ns("")];
                let _: () = msg_send![&*self.field,setHidden:false];
            }
            if fresh || !self.key() {
                let _: () =
                    msg_send![&*self.win,makeKeyAndOrderFront:std::ptr::null::<AnyObject>()];
                let _: bool = msg_send![&*self.win,makeFirstResponder:&*self.field];
            }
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
    pub fn hide(&self) {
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
            let center: Id = msg_send![&*crate::mac::workspace(), notificationCenter];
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
    pub fn menu(&self, options: &[OptionRow], p: (f64, f64)) {
        unsafe {
            let menu = build_menu(options, &self.view);
            let _: bool = msg_send![&*menu,popUpMenuPositioningItem:std::ptr::null::<AnyObject>(),atLocation:NSPoint::new(p.0,p.1),inView:std::ptr::null::<AnyObject>()];
        }
    }
    pub fn test_level(&self) {
        unsafe {
            let _: () = msg_send![&*self.win,setLevel:0isize];
            let _: () = msg_send![&*self.win, display];
        }
    }
    pub fn number(&self) -> u32 {
        self.win.windowNumber() as u32
    }
    pub fn snapshot(&self, file: &str) {
        unsafe {
            let a = self.view.bounds();
            let rep: Id = msg_send![&*self.view,bitmapImageRepForCachingDisplayInRect:a];
            let _: () = msg_send![&*self.view,cacheDisplayInRect:a,toBitmapImageRep:&*rep];
            let props: Id = msg_send![class!(NSDictionary), dictionary];
            let data: Id = msg_send![&*rep,representationUsingType:4usize,properties:&*props];
            let ok: bool = msg_send![&*data,writeToFile:&*ns(file),atomically:true];
            assert!(ok);
        }
    }
}
pub struct OptionRow {
    pub name: String,
    pub tag: usize,
    pub checked: bool,
    pub sub: Vec<OptionRow>,
}
impl OptionRow {
    pub fn new(name: impl Into<String>, tag: usize, checked: bool) -> Self {
        Self {
            name: name.into(),
            tag,
            checked,
            sub: vec![],
        }
    }
    pub fn sep() -> Self {
        Self::new("", 0, false)
    }
    pub fn group(name: &str, sub: Vec<Self>) -> Self {
        Self {
            name: name.into(),
            sub,
            tag: 0,
            checked: false,
        }
    }
}
fn build_menu(options: &[OptionRow], target: &Canvas) -> Id {
    unsafe {
        let menu: Id = msg_send![class!(NSMenu), new];
        let _: () = msg_send![&*menu,setAutoenablesItems:false];
        for item in options {
            let el: Id = if item.name.is_empty() {
                msg_send![class!(NSMenuItem), separatorItem]
            } else {
                let raw: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
                let el: Id = msg_send![raw,initWithTitle:&*ns(&item.name),action:sel!(onMenu:),keyEquivalent:&*ns("")];
                let _: () = msg_send![&*el,setTag:item.tag as isize];
                let _: () = msg_send![&*el,setTarget:target];
                let _: () = msg_send![&*el,setEnabled:item.tag!=0 || !item.sub.is_empty()];
                if item.checked {
                    let _: () = msg_send![&*el,setState:1isize];
                }
                if !item.sub.is_empty() {
                    let _: () = msg_send![&*el,setSubmenu:&*build_menu(&item.sub,target)];
                }
                el
            };
            let _: () = msg_send![&*menu,addItem:&*el];
        }
        menu
    }
}
