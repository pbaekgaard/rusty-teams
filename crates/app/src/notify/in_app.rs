use std::collections::HashMap;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::center::{CallToast, NotificationCenter};
use super::layout::{EDGE_MARGIN, HIDE_ALL_HEIGHT, SIDE_MARGIN, STACK_GAP, TOAST_WIDTH};
use super::meeting_view::MeetingToastView;
use super::ring_view::RingView;
use super::toast::{PillView, ToastView};
use crate::theme;

/// The notification stack drawn over the main window, for "keep notifications inside the app":
/// the same cards the notification windows show, stacked in the chosen corner.
pub struct InAppNotifications {
    center: Entity<NotificationCenter>,
    toasts: HashMap<u64, Entity<ToastView>>,
    rings: HashMap<u64, Entity<RingView>>,
    meetings: HashMap<u64, Entity<MeetingToastView>>,
    pill: Option<Entity<PillView>>,
    _subscription: Subscription,
}

impl InAppNotifications {
    pub fn new(center: Entity<NotificationCenter>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.observe(&center, |_, _, cx| cx.notify());
        InAppNotifications {
            center,
            toasts: HashMap::new(),
            rings: HashMap::new(),
            meetings: HashMap::new(),
            pill: None,
            _subscription: subscription,
        }
    }

    fn forget_all(&mut self) {
        self.toasts.clear();
        self.rings.clear();
        self.meetings.clear();
        self.pill = None;
    }
}

fn card(height: f32, content: impl IntoElement) -> Div {
    div()
        .w(px(TOAST_WIDTH))
        .h(px(height))
        .flex_none()
        .shadow(theme::toast_shadow())
        .child(content)
}

impl Render for InAppNotifications {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(cards) = self.center.read(cx).in_app_cards(cx) else {
            self.forget_all();
            return div().into_any_element();
        };
        let center = self.center.clone();
        let mut column = Vec::new();
        if cards.hide_all {
            let pill = self
                .pill
                .get_or_insert_with(|| cx.new(|cx| PillView::new(center.clone(), cx)))
                .clone();
            column.push(card(HIDE_ALL_HEIGHT, pill));
        } else {
            self.pill = None;
        }
        self.toasts
            .retain(|id, _| cards.toasts.iter().any(|(shown, _)| shown == id));
        for (id, height) in &cards.toasts {
            let view = self
                .toasts
                .entry(*id)
                .or_insert_with(|| {
                    cx.new(|cx| ToastView::new(center.clone(), *id, window, cx).embedded())
                })
                .clone();
            column.push(card(*height, view));
        }
        self.rings.retain(|id, _| {
            cards
                .calls
                .iter()
                .any(|(key, _)| *key == CallToast::Ring(*id))
        });
        self.meetings.retain(|id, _| {
            cards
                .calls
                .iter()
                .any(|(key, _)| *key == CallToast::Meeting(*id))
        });
        for (key, height) in &cards.calls {
            let view = match *key {
                CallToast::Ring(id) => self
                    .rings
                    .entry(id)
                    .or_insert_with(|| {
                        cx.new(|cx| RingView::new(center.clone(), id, cx).embedded())
                    })
                    .clone()
                    .into_any_element(),
                CallToast::Meeting(id) => self
                    .meetings
                    .entry(id)
                    .or_insert_with(|| {
                        cx.new(|cx| MeetingToastView::new(center.clone(), id, cx).embedded())
                    })
                    .clone()
                    .into_any_element(),
            };
            column.push(card(*height, view));
        }
        if column.is_empty() {
            return div().into_any_element();
        }
        let (bottom, right) = (cards.corner.is_bottom(), cards.corner.is_right());
        h_flex()
            .absolute()
            .when(bottom, |stack| stack.bottom(px(EDGE_MARGIN)))
            .when(!bottom, |stack| stack.top(px(EDGE_MARGIN)))
            .when(right, |stack| stack.right(px(SIDE_MARGIN)))
            .when(!right, |stack| stack.left(px(SIDE_MARGIN)))
            .child(v_flex().gap(px(STACK_GAP)).children(column))
            .into_any_element()
    }
}
