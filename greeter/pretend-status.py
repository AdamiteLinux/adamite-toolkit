"""Stands in for UPower and NetworkManager, with a battery at 87% and a good Wi-Fi signal, and for fprintd.

The pretend fingerprint reader sees a finger after 2 seconds. It's the right one, unless /tmp/finger has
another result, such as "verify-no-match". With "none", nobody has saved a finger.
"""

import pathlib

from gi.repository import Gio, GLib

UPOWER = "org.freedesktop.UPower"
NETWORK = "org.freedesktop.NetworkManager"
NM = "/org/freedesktop/NetworkManager"
WIFI = f"{NM}/Devices/1"
POINT = f"{NM}/AccessPoint/1"

OBJECTS = [
    (
        "/org/freedesktop/UPower/devices/DisplayDevice",
        f"{UPOWER}.Device",
        {"IsPresent": ("b", True), "Percentage": ("d", 87), "State": ("u", 2)},
    ),
    (NM, NETWORK, {"PrimaryConnectionType": ("s", "802-11-wireless"), "Devices": ("ao", [WIFI])}),
    (WIFI, f"{NETWORK}.Device", {"DeviceType": ("u", 2)}),
    (WIFI, f"{NETWORK}.Device.Wireless", {"ActiveAccessPoint": ("o", POINT)}),
    (POINT, f"{NETWORK}.AccessPoint", {"Strength": ("y", 70)}),
]

bus = Gio.bus_get_sync(Gio.BusType.SYSTEM)
for path, interface, values in OBJECTS:
    properties = "".join(f'<property name="{n}" type="{t}" access="read"/>' for n, (t, _) in values.items())
    node = Gio.DBusNodeInfo.new_for_xml(f'<node><interface name="{interface}">{properties}</interface></node>')
    read = lambda *args, values=values: GLib.Variant(*values[args[4]])
    bus.register_object(path, node.interfaces[0], None, read, None)

FPRINT = "net.reactivated.Fprint"
READER = "/net/reactivated/Fprint/Device/0"
FINGER = pathlib.Path("/tmp/finger")
MANAGER_XML = f"""<node><interface name="{FPRINT}.Manager">
<method name="GetDevices"><arg type="ao" direction="out"/></method>
<method name="GetDefaultDevice"><arg type="o" direction="out"/></method></interface></node>"""
READER_XML = f"""<node><interface name="{FPRINT}.Device">
<method name="ListEnrolledFingers"><arg type="s" direction="in"/><arg type="as" direction="out"/></method>
<method name="Claim"><arg type="s" direction="in"/></method><method name="Release"/>
<method name="VerifyStart"><arg type="s" direction="in"/></method><method name="VerifyStop"/>
<property name="scan-type" type="s" access="read"/><property name="name" type="s" access="read"/>
</interface></node>"""


def reader(_bus, sender, path, interface, method, _args, call):
    result = FINGER.read_text().strip() if FINGER.exists() else "verify-match"

    def tell(signal, values):
        bus.emit_signal(sender, path, interface, signal, values)

    def touch():
        tell("VerifyStatus", GLib.Variant("(sb)", (result, True)))

    replies = {
        "GetDevices": ("(ao)", ([READER],)),
        "GetDefaultDevice": ("(o)", (READER,)),
        "ListEnrolledFingers": ("(as)", ([] if result == "none" else ["right-index-finger"],)),
    }
    call.return_value(GLib.Variant(*replies[method]) if method in replies else None)
    if method == "VerifyStart":
        tell("VerifyFingerSelected", GLib.Variant("(s)", ("any",)))
        GLib.timeout_add(2000, touch)


for path, xml in (("/net/reactivated/Fprint/Manager", MANAGER_XML), (READER, READER_XML)):
    interface = Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0]
    bus.register_object(path, interface, reader, lambda *_: GLib.Variant("s", "press"), None)
for name in (UPOWER, NETWORK, FPRINT):
    Gio.bus_own_name_on_connection(bus, name, Gio.BusNameOwnerFlags.NONE, None, None)
GLib.MainLoop().run()
