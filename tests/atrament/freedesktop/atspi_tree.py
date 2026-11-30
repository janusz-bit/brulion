# The tree an AT-SPI client sees of one application (tst_atrament_atspi): pyatspi, as Orca and
# Accerciser read it.
#   atspi_tree.py tree <application> [<to click>] [<to focus>]
#       one line per object, `role|name|states` indented by depth; "clicked" after the first
#       action of the object named, "focus True" after its Component.GrabFocus
#   atspi_tree.py details <application> <name>
#       that object's description, child count, index, attributes, extents (window), interfaces,
#       text (count, all of it, caret) and value (current, min, max, step), then the value set to 75
#   atspi_tree.py events <application>
#       prints "listening", then the focus events that come within 5 s ("focus <name>")
import sys

import pyatspi
from gi.repository import GLib


def application(name):
    desktop = pyatspi.Registry.getDesktop(0)
    seen = []
    for app in desktop:
        if app is not None and app.name == name:
            return app
        seen.append(None if app is None else app.name)
    raise SystemExit("no application %s among %r" % (name, seen))


def walk(obj, depth):
    states = sorted(str(s).replace("STATE_", "").lower() for s in obj.getState().getStates())
    print("  " * depth + obj.getRoleName() + "|" + obj.name + "|" + ",".join(states))
    for child in obj:
        walk(child, depth + 1)


def find(obj, name):
    if obj.name == name:
        return obj
    for child in obj:
        found = find(child, name)
        if found is not None:
            return found
    return None


def get_all(obj, interface):
    """Properties.GetAll on the object, over the accessibility bus itself (Gio)."""
    from gi.repository import Gio

    session = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    address = session.call_sync("org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None, None,
                                Gio.DBusCallFlags.NONE, 3000, None).unpack()[0]
    bus = Gio.DBusConnection.new_for_address_sync(
        address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
    reply = bus.call_sync(obj.parent.app.bus_name, obj.path, "org.freedesktop.DBus.Properties", "GetAll",
                          GLib.Variant("(s)", (interface,)), None, Gio.DBusCallFlags.NONE, 3000, None)
    return reply.unpack()[0].keys()


def details(obj):
    print("description=" + obj.description)
    print("children=%d index=%d" % (obj.childCount, obj.getIndexInParent()))
    print("attributes=" + ",".join(sorted(obj.getAttributes())))
    print("parent=" + obj.parent.getRoleName())
    print("interfaces=" + ",".join(sorted(pyatspi.listInterfaces(obj))))
    print("getall=" + ",".join(sorted(get_all(obj, "org.a11y.atspi.Accessible"))))
    extents = obj.queryComponent().getExtents(pyatspi.WINDOW_COORDS)
    print("extents=%d,%d,%d,%d" % (extents.x, extents.y, extents.width, extents.height))
    hit = obj.parent.queryComponent().getAccessibleAtPoint(extents.x + 2, extents.y + 2, pyatspi.WINDOW_COORDS)
    print("at-point=" + (hit.name if hit is not None else ""))
    try:
        text = obj.queryText()
        print("text=%d|%s|%d" % (text.characterCount, text.getText(0, -1), text.caretOffset))
        print("caret-set=" + str(text.setCaretOffset(1)))
    except NotImplementedError:
        pass
    try:
        value = obj.queryValue()
        print("value=%g|%g|%g|%g" % (value.currentValue, value.minimumValue, value.maximumValue, value.minimumIncrement))
        value.currentValue = 75
        print("value-set")
    except NotImplementedError:
        pass


def events(app):
    loop = GLib.MainLoop()

    def on_focus(event):
        if event.detail1:
            print("focus " + event.source.name, flush=True)
            loop.quit()

    pyatspi.Registry.registerEventListener(on_focus, "object:state-changed:focused")
    print("listening", flush=True)
    GLib.timeout_add(5000, loop.quit)
    loop.run()


mode, name = sys.argv[1], sys.argv[2]
app = application(name)
if mode == "tree":
    walk(app, 0)
    print("app-parent=" + app.parent.getRoleName())
    if len(sys.argv) > 3 and sys.argv[3]:
        find(app, sys.argv[3]).queryAction().doAction(0)
        print("clicked")
    if len(sys.argv) > 4:
        print("focus " + str(find(app, sys.argv[4]).queryComponent().grabFocus()))
elif mode == "details":
    details(find(app, sys.argv[3]))
elif mode == "events":
    events(app)
