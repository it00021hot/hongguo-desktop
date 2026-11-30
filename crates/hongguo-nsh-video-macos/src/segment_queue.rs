use std::{cell::RefCell, rc::Rc};

use hongguo_nsh_video_api::segment_queue::{self, Event, Props};
use nsh_platform_macos::{ComponentContext, Components, NativeComponent, objc2_app_kit::NSView};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained};
use objc2_foundation::{
    NSObjectProtocol, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSTimer,
};
use objc2_quartz_core::CALayer;
use serde::Deserialize;
use serde_json::Value;

#[path = "segment/media.rs"]
mod media;
#[path = "segment/output.rs"]
mod output;
#[path = "segment/timeline.rs"]
mod timeline;

use output::Output;

const POLL_SECONDS: f64 = 0.02;

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "GuavaSegmentQueueView"]
    struct QueueView;

    unsafe impl NSObjectProtocol for QueueView {}

    impl QueueView {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }
    }
);

pub(super) fn register(components: &Components) {
    components.register(
        segment_queue::COMPONENT,
        Rc::new(|context: ComponentContext| {
            let mtm = MainThreadMarker::new().expect("AppKit component requires the main thread");
            let view: Retained<QueueView> =
                unsafe { msg_send![QueueView::alloc(mtm), initWithFrame: NSRect::ZERO] };
            let state = Rc::new(RefCell::new(Output::new(context.clone())));
            if let Ok(output) = state.borrow().as_ref() {
                let layer = unsafe { &*(Retained::as_ptr(&output.layer) as *const CALayer) };
                view.setLayer(Some(layer));
                view.setWantsLayer(true);
            }
            let weak = Rc::downgrade(&state);
            let callback = block2::RcBlock::new(move |_| {
                if let Some(state) = weak.upgrade()
                    && let Ok(mut state) = state.try_borrow_mut()
                    && let Ok(output) = state.as_mut()
                {
                    output.poll();
                }
            });
            let timer = unsafe {
                NSTimer::timerWithTimeInterval_repeats_block(POLL_SECONDS, true, &callback)
            };
            unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
            Box::new(Host {
                view,
                state,
                timer,
                context,
            })
        }),
    );
}

struct Host {
    view: Retained<QueueView>,
    state: Rc<RefCell<Result<Output, ComponentContext>>>,
    timer: Retained<NSTimer>,
    context: ComponentContext,
}

impl NativeComponent for Host {
    fn view(&self) -> Retained<NSView> {
        Retained::into_super(self.view.clone())
    }

    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        if name != segment_queue::PROP {
            return;
        }
        let Some(value) = value else {
            return;
        };
        let Ok(props) = Props::deserialize(value) else {
            return;
        };
        let url = props.current.url.clone();
        let result = match self.state.borrow_mut().as_mut() {
            Ok(output) => output.configure(props),
            Err(_) => Err("The system sample renderers are unavailable".to_owned()),
        };
        if let Err(detail) = result {
            emit(&self.context, Event::Error { url, detail });
        }
    }

    fn command(&mut self, name: &str, args: &Value) {
        if name == segment_queue::SEEK
            && let Some(seconds) = args
                .as_f64()
                .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            && let Ok(output) = self.state.borrow_mut().as_mut()
        {
            output.seek(seconds);
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.timer.invalidate();
        if let Ok(output) = self.state.borrow_mut().as_mut() {
            output.stop();
        }
    }
}

fn emit(context: &ComponentContext, event: Event) {
    if let Ok(data) = serde_json::to_value(event) {
        context.emit(segment_queue::EVENT, data);
    }
}
