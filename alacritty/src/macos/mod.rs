use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSDictionary, NSObject,
    NSObjectProtocol, NSString, NSUserDefaults, ns_string,
};
use winit::event_loop::EventLoopProxy;

use crate::cli::WindowOptions;
use crate::event::{Event, EventType};

pub mod locale;
pub mod proc;

const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");

define_class!(
    // SAFETY: NSObject has no subclassing requirements; this class has no Drop impl.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = EventLoopProxy<Event>]
    struct ReopenEventHandler;

    // SAFETY: NSObjectProtocol has no additional requirements.
    unsafe impl NSObjectProtocol for ReopenEventHandler {}

    impl ReopenEventHandler {
        // SAFETY: NSAppleEventManager invokes this selector with the event and reply descriptors.
        #[unsafe(method(handleReopen:withReplyEvent:))]
        fn handle_reopen(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            let event = Event::new(EventType::CreateWindow(WindowOptions::default()), None);
            let _ = self.ivars().send_event(event);
        }
    }
);

/// Keep the reopen event target alive without replacing winit's application delegate.
pub struct ReopenHandler {
    _handler: Retained<ReopenEventHandler>,
}

impl ReopenHandler {
    pub fn new(proxy: EventLoopProxy<Event>) -> Self {
        let mtm = MainThreadMarker::new().expect("reopen handler must run on the main thread");
        let handler = ReopenEventHandler::alloc(mtm).set_ivars(proxy);
        // SAFETY: NSObject's init returns an initialized instance of this class.
        let handler: Retained<ReopenEventHandler> = unsafe { msg_send![super(handler), init] };
        let manager = NSAppleEventManager::sharedAppleEventManager();
        // SAFETY: The target implements the selector with NSAppleEventManager's signature.
        // AEEventClass and AEEventID are both UInt32; using msg_send avoids a CoreServices
        // dependency solely for these two type aliases.
        unsafe {
            let _: () = msg_send![&*manager,
                setEventHandler: &*handler,
                andSelector: sel!(handleReopen:withReplyEvent:),
                forEventClass: CORE_EVENT_CLASS,
                andEventID: REOPEN_APPLICATION,
            ];
        }
        Self { _handler: handler }
    }
}

impl Drop for ReopenHandler {
    fn drop(&mut self) {
        // SAFETY: Both event identifiers have the UInt32 types required by this selector.
        unsafe {
            let _: () = msg_send![&*NSAppleEventManager::sharedAppleEventManager(),
                removeEventHandlerForEventClass: CORE_EVENT_CLASS,
                andEventID: REOPEN_APPLICATION,
            ];
        }
    }
}

pub fn disable_autofill() {
    unsafe {
        NSUserDefaults::standardUserDefaults().registerDefaults(
            &NSDictionary::<NSString, AnyObject>::from_slices(
                &[ns_string!("NSAutoFillHeuristicControllerEnabled")],
                &[ns_string!("NO")],
            ),
        );
    }
}
