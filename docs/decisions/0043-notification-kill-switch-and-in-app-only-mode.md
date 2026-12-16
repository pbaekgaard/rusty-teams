# ADR 0043: A notification kill switch and an in-app-only mode

## Context

Notifications had a timed pause and many per-kind switches, but no single switch to turn all of them off, and no way to see them without separate popup windows or desktop notifications.

## Decision

- A new notification setting, "Turn off all notifications", silences everything the notification center would present: message, agent, status and own-feature toasts, desktop notifications, sounds, incoming-call ring cards and ringtones, meeting reminders and chimes, and the taskbar flash. It is local to this app, stored with the other notification settings, and off by default. Unread badges and the tray stay. It is separate from the timed pause.
- A second setting, "Show notifications inside Rusty Teams only", keeps everything in the main window. Message toasts, ring cards and meeting reminders are drawn as an overlay in the chosen corner of the window, using the same views the popup windows use. No popup windows open and no desktop notifications are published. Sounds and the taskbar flash still work. It is off by default, and the kill switch wins over it.

## Consequences

- With the kill switch on, an incoming call does not ring or show a card. The call is still visible in the app. This is deliberate ("completely"), but it is the sharpest edge of the setting.
- In-app notifications are only seen while the main window is on screen. When it is hidden to the tray or minimised, there is no popup, only the sound and flash.
