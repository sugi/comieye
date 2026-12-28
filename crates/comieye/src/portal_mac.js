ObjC.import("AppKit");

/** Returns the path of the chosen program, or nothing. */
function run([path, title, other]) {
  const list = $.NSWorkspace.sharedWorkspace.URLsForApplicationsToOpenURL($.NSURL.fileURLWithPath(path));
  const programs = new Map();
  for (let i = 0; i < list.count; i++) {
    const url = list.objectAtIndex(i), place = url.path.js;
    if ($.NSBundle.bundleWithURL(url).bundleIdentifier.js === "org.comieye.comieye") continue;
    const name = $.NSFileManager.defaultManager.displayNameAtPath(place).js;
    programs.set(programs.has(name) ? `${name} (${place})` : name, place);
  }
  $.NSApplication.sharedApplication.setActivationPolicy($.NSApplicationActivationPolicyAccessory);
  $.NSApplication.sharedApplication.activateIgnoringOtherApps(true);
  const me = Application.currentApplication(), text = { withTitle: title, withPrompt: path.split("/").pop() };
  me.includeStandardAdditions = true;
  if (programs.size) {
    const names = [...programs.keys()], chosen = me.chooseFromList([...names, other], { ...text, defaultItems: [names[0]] });
    if (!chosen) return "";
    if (chosen[0] !== other) return programs.get(chosen[0]);
  }
  try {
    return me.chooseApplication({ ...text, as: "alias" }).toString();
  } catch (e) {
    if (e.errorNumber === -128) return "";
    throw e;
  }
}
