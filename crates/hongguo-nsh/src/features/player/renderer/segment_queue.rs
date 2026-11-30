use hongguo_nsh_video_api::segment_queue::{self, Event, Item, Props};
use nsh_core::prelude::*;

use super::{PREFETCH_AHEAD_SECONDS, State, Window, Windows};

pub(super) fn mount(state: State, windows: Windows, duration: f64) -> View {
    let reference = state.control.reference;
    state
        .control
        .seek_router
        .replace(Some(std::rc::Rc::new(move |at| {
            let current = windows.current.get_untracked();
            let end = current.next_at.unwrap_or(duration);
            if at >= current.origin && at < end {
                if windows.awaiting.get_untracked().is_some() {
                    windows.cancel();
                    windows.prepared.set(None);
                }
                reference.command(segment_queue::SEEK, (at - current.origin).into());
            } else {
                windows.request(at, true);
            }
        })));

    effect(move || {
        if let Some(target) = windows.awaiting.get()
            && let Some(prepared) = windows
                .prepared
                .get()
                .filter(|prepared| prepared.target == target)
        {
            windows.show(prepared);
        }
    });

    let prefetch = stored(None::<String>);
    view().flex_1().child(
        native(segment_queue::COMPONENT)
            .flex_1()
            .element_ref(&reference)
            .opacity(state.opacity)
            .bind_motion(&state.motion)
            .prop(segment_queue::PROP, move || {
                let current = windows.current.get();
                let next = windows.prepared.get().filter(|next| {
                    current.next_at == Some(next.target) && windows.awaiting.get().is_none()
                });
                let props = Props {
                    current: descriptor(&current),
                    next: next.as_ref().map(descriptor),
                    paused: state.paused.get() || windows.awaiting.get().is_some(),
                    muted: state.muted.get(),
                    volume: state.volume.get(),
                    rate: state.rate.get(),
                    progress_interval_ms: state.interval.get() as u32,
                    duration_seconds: duration,
                    resize_mode: state.resize_mode.get(),
                };
                serde_json::to_value(props).expect("typed segment queue props")
            })
            .on_native_event(move |event: &nsh_core::element::NativeEvent| {
                if event.name.as_ref() != segment_queue::EVENT {
                    return;
                }
                let Ok(event) = serde_json::from_value::<Event>(event.data.clone()) else {
                    return;
                };
                let mut current = windows.current.get_untracked();
                let callbacks = windows.callbacks.get();
                match event {
                    Event::Ready { url, width, height } if current.lease.url() == url => {
                        (callbacks.load)(&VideoInfo {
                            duration: duration as f32,
                            size: nsh_core::geometry::Size::new(
                                device_px(width),
                                device_px(height),
                            ),
                        });
                    }
                    Event::Progress { url, seconds } => {
                        if current.lease.url() != url {
                            let Some(next) = windows
                                .prepared
                                .get_untracked()
                                .filter(|next| next.lease.url() == url)
                            else {
                                return;
                            };
                            windows.show(next.clone());
                            current = next;
                        }
                        if windows.awaiting.get_untracked().is_some() {
                            return;
                        }
                        let position = (current.origin + seconds).min(duration);
                        if let Some(next) = current.next_at
                            && next - position <= PREFETCH_AHEAD_SECONDS
                            && prefetch.get().as_deref() != Some(url.as_str())
                        {
                            prefetch.replace(Some(url));
                            windows.request(next, false);
                        }
                        (callbacks.progress)(&VideoProgress {
                            current_time: position as f32,
                            duration: duration as f32,
                        });
                    }
                    Event::Buffer { url, buffering } if current.lease.url() == url => {
                        (callbacks.buffer)(&buffering)
                    }
                    Event::End { url } if current.lease.url() == url => {
                        if let Some(next) = current.next_at {
                            windows.request(next, true);
                        } else {
                            (callbacks.end)();
                        }
                    }
                    Event::Error { url, detail } => windows.reject(&url, &detail),
                    _ => {}
                }
            }),
    )
}

fn descriptor(window: &Window) -> Item {
    Item {
        url: window.lease.url().to_owned(),
        origin_seconds: window.origin,
        start_seconds: (window.target - window.origin).max(0.0),
        end_seconds: window.next_at.map(|end| end - window.origin),
    }
}

fn device_px(value: f64) -> nsh_core::geometry::DevicePixels {
    nsh_core::geometry::DevicePixels(value.round() as i32)
}
