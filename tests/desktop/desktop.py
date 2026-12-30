# A pretend desktop on a private bus: notifications, file chooser, settings
import dbus, dbus.service, sys
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
DBusGMainLoop(set_as_default=True)
bus=dbus.SessionBus(); log=lambda *a: print(*a,flush=True)
class N(dbus.service.Object):
    @dbus.service.method("org.freedesktop.Notifications",in_signature="susssasa{sv}i",out_signature="u")
    def Notify(self,app,replaces,icon,title,body,actions,hints,timeout): log("NOTIFY",app,title,body,dict(hints)); return 7
class R(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.portal.Request",signature="ua{sv}")
    def Response(self,c,r): pass
class P(dbus.service.Object):
    @dbus.service.method("org.freedesktop.portal.Settings",in_signature="ss",out_signature="v")
    def Read(self,a,b): log("READ",a,b); return dbus.UInt32(1,variant_level=2)
    @dbus.service.signal("org.freedesktop.portal.Settings",signature="ssv")
    def SettingChanged(self,a,b,c): pass
    def chooser(self,sender,title,options,uris):
        log(title,{str(k):(v if k!="current_folder" else bytes(v)) for k,v in options.items()})
        path="/org/freedesktop/portal/desktop/request/"+sender[1:].replace(".","_")+"/"+options["handle_token"]
        r=R(bus,path); code=1 if title=="cancel" else 0
        def go(): r.Response(dbus.UInt32(code),{} if code else {"uris":dbus.Array(uris,signature="s")}); r.remove_from_connection()
        GLib.timeout_add(30,go); return dbus.ObjectPath(path)
    @dbus.service.method("org.freedesktop.portal.FileChooser",in_signature="ssa{sv}",out_signature="o",sender_keyword="s")
    def OpenFile(self,p,t,o,s=None): return self.chooser(s,t,o,["file://"+sys.argv[1]+"/a%20%D1%84.txt"])
    @dbus.service.method("org.freedesktop.portal.FileChooser",in_signature="ssa{sv}",out_signature="o",sender_keyword="s")
    def SaveFile(self,p,t,o,s=None): return self.chooser(s,t,o,["file://"+sys.argv[1]+"/new.txt"])
a=dbus.service.BusName("org.freedesktop.Notifications",bus); b=dbus.service.BusName("org.freedesktop.portal.Desktop",bus)
N(bus,"/org/freedesktop/Notifications"); p=P(bus,"/org/freedesktop/portal/desktop")
if len(sys.argv)>2: GLib.timeout_add(int(sys.argv[2]),lambda: p.SettingChanged("org.freedesktop.appearance","color-scheme",dbus.UInt32(2,variant_level=1)))
log("ready"); GLib.MainLoop().run()
