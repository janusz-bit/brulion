#pragma once
// The seat's two selections on Wayland (waylandselection.h): the clipboard through wl_data_device,
// the primary selection (what is selected, pasted with a middle click) through
// primary-selection-unstable-v1 — each protocol's objects and calls for Selection. The data
// device's drag events go to its hooks' Drag.
#include "wayland/waylandselection.h"

struct wl_data_device_manager;
struct wl_data_device;
struct wl_data_source;
struct wl_data_offer;
struct zwp_primary_selection_device_manager_v1;
struct zwp_primary_selection_device_v1;
struct zwp_primary_selection_source_v1;
struct zwp_primary_selection_offer_v1;

namespace brulion::atrament::wayland {

class Drag;

struct DataDeviceProtocol {
    // The drag the device's enter, motion, leave and drop go to (waylanddrag.h; null: none).
    struct Hooks {
        Drag *drag = nullptr;
    };
    using Manager = wl_data_device_manager;
    using Device = wl_data_device;
    using Source = wl_data_source;
    using Offer = wl_data_offer;
    using Owner = Selection<DataDeviceProtocol>;
    static Device *getDevice(Manager *, wl_seat *);
    static void listenToDevice(Device *, Owner *);
    static void releaseDevice(Device *);
    static Source *createSource(Manager *);
    static void listenToSource(Source *, Owner *);
    static void offer(Source *, const char *type);
    static void setSelection(Device *, Source *, std::uint32_t serial);
    static void destroySource(Source *);
    static void listenToOffer(Offer *, Owner *);
    static void receive(Offer *, const char *type, int fd);
    static void destroyOffer(Offer *);
    static void flush(wl_display *);
};

struct PrimarySelectionProtocol {
    struct Hooks { };
    using Manager = zwp_primary_selection_device_manager_v1;
    using Device = zwp_primary_selection_device_v1;
    using Source = zwp_primary_selection_source_v1;
    using Offer = zwp_primary_selection_offer_v1;
    using Owner = Selection<PrimarySelectionProtocol>;
    static Device *getDevice(Manager *, wl_seat *);
    static void listenToDevice(Device *, Owner *);
    static void releaseDevice(Device *);
    static Source *createSource(Manager *);
    static void listenToSource(Source *, Owner *);
    static void offer(Source *, const char *type);
    static void setSelection(Device *, Source *, std::uint32_t serial);
    static void destroySource(Source *);
    static void listenToOffer(Offer *, Owner *);
    static void receive(Offer *, const char *type, int fd);
    static void destroyOffer(Offer *);
    static void flush(wl_display *);
};

using Clipboard = Selection<DataDeviceProtocol>;
using PrimarySelection = Selection<PrimarySelectionProtocol>;

extern template class Selection<DataDeviceProtocol>;
extern template class Selection<PrimarySelectionProtocol>;

} // namespace brulion::atrament::wayland
