#!/usr/bin/env bash
# TEMPORARY
set -x
A=io.github.mr_u0b0dy.audioninja
adb install -r target/android/audio-ninja-android-test.apk
adb shell monkey -p $A -c android.intent.category.LAUNCHER 1 > /dev/null 2>&1
sleep 12
adb shell 'uiautomator dump /data/local/tmp/ui.xml; cat /data/local/tmp/ui.xml' | tr '<' '\n' | grep -oE 'text="[^"]+"|package="[^"]+"' | sort | uniq -c
adb shell dumpsys package $A | grep -E "granted=" | head
adb shell 'which nc xxd tcpdump; ip -4 addr | grep inet; ip rule | head -40; ip route get 224.0.0.251; cat /proc/net/igmp'
hex=$(node -e '
const l=(p)=>Buffer.concat([...p.flatMap(x=>[Buffer.from([x.length]),Buffer.from(x)]),Buffer.from([0])]);
const u=(v,n)=>{const b=Buffer.alloc(n);b.writeUIntBE(v,0,n);return b};
const s=["_audio-ninja","_tcp","local"],h=["audio-ninja-studio","local"];
const r=(o,t,d)=>Buffer.concat([l(o),u(t,2),u(1,2),u(120,4),u(d.length,2),d]);
console.log(Buffer.concat([...[0,0x8400,0,4,0,0].map(n=>u(n,2)),r(s,12,l(["studio",...s])),r(["studio",...s],33,Buffer.concat([u(0,4),u(8080,2),l(h)])),r(["studio",...s],16,Buffer.concat([u(13,1),Buffer.from("version=0.0.0")])),r(h,1,Buffer.from([10,1,0,4]))]).toString("hex"))')
echo "$hex"
for how in "nc -u -w 1 224.0.0.251 5353" "nc -u -w 1 -p 5353 224.0.0.251 5353" "nc -u -w 1 -s \$(ip -4 -o addr show wlan0 | sed 's/.*inet \([0-9.]*\).*/\1/') 224.0.0.251 5353"; do
  echo "== $how"; adb shell "echo $hex | xxd -r -p | timeout 1 $how; echo rc=\$?"; sleep 3
  adb shell 'uiautomator dump /data/local/tmp/ui.xml > /dev/null; cat /data/local/tmp/ui.xml' | grep -o 'studio' | head -1
done
adb shell dumpsys servicediscovery | tail -60
adb logcat -d | grep -iE "nsd|mdns" | tail -30
adb shell pm uninstall $A
