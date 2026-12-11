import { signal, Text, View } from "nsh";
import { demoOptions, getApp, initializeApp, toFirebaseError } from "nsh-firebase/core";
import {
  deleteInstallations,
  getId,
  getInstallations,
  getToken,
  Installations,
  onIdChange,
} from "nsh-firebase/installations";
import type { KeyValueStore } from "nsh-firebase/installations";

const rejectingStore: KeyValueStore = {
  get: () => Promise.reject(new Error("the store is closed")),
  set: () => Promise.reject(new Error("the store is closed")),
  remove: () => Promise.reject(new Error("the store is closed")),
};

export function InstallationsExerciseApp() {
  const app = initializeApp(demoOptions());
  const installations = getInstallations(app);
  const line = signal("idle");
  const restored = signal("restored: never");

  const call = (name: string, run: () => Promise<string>) => {
    run()
      .then((value) => line.set(`${name}: ${value}`))
      .catch((error) => line.set(`${name}: ${toFirebaseError(error).message}`));
  };

  const due = () => line.set(`due: ${installations.tokenDue()}`);
  const expires = () => {
    const at = installations.tokenExpiresAtMs();
    line.set(at === null ? "expires: none" : `expires: ${at}`);
  };

  const changes = signal("changes:");
  let stopListening = () => {};
  const listen = () => {
    const offThrowing = onIdChange(installations, () => {
      throw new Error("a listener threw");
    });
    const off = onIdChange(installations, (id) => changes.set(`${changes()} ${id}`));
    stopListening = () => {
      offThrowing();
      off();
    };
    line.set("listening");
  };
  const unlisten = () => {
    stopListening();
    line.set("not listening");
  };

  const together = async () => {
    const [first, second, token, again] = await Promise.all([
      getId(installations),
      getId(installations),
      getToken(installations),
      installations.getToken(),
    ]);
    return `${first === second} ${token} ${again}`;
  };

  const remove = async () => {
    await deleteInstallations(installations);
    return String(installations.id());
  };

  const removeWhileRegistering = async () => {
    await installations.restored();
    const id = installations.getId();
    await Promise.resolve();
    const refused = await installations.delete().then(
      () => "deleted",
      (error) => toFirebaseError(error).code,
    );
    return `${refused} ${(await id).length}`;
  };

  const withoutStore = async () => {
    const memoryOnly = new Installations(app, rejectingStore);
    const id = await memoryOnly.getId();
    const kept = id === (await memoryOnly.getId());
    await memoryOnly.delete();
    return `${kept} ${memoryOnly.id()} ${getInstallations(app) === installations}`;
  };

  const reinstall = () => {
    const second = new Installations(getApp(app.name));
    void second.restored().then(() => {
      restored.set(
        `restored: fid=${second.id() ?? "none"} refresh=${second.refreshToken() ?? "none"}`,
      );
    });
  };

  const button = (id: string, label: string, onPress: () => void) => (
    <View testID={id} role="button" onPress={onPress} class="bg-primary p-2">
      <Text class="text-primary-foreground">{label}</Text>
    </View>
  );

  return (
    <View class="flex-1 gap-2 bg-background p-4">
      <Text testID="line">{line()}</Text>
      <Text testID="restored">{restored()}</Text>
      <Text testID="changes">{changes()}</Text>
      {button("get-id", "get id", () => call("id", () => installations.getId()))}
      {button("get-token", "get token", () => call("token", () => installations.getToken()))}
      {button("force", "force", () => call("refresh", () => installations.getToken(true)))}
      {button("due", "due?", due)}
      {button("expires", "expires", expires)}
      {button("reinstall", "reinstall", reinstall)}
      {button("together", "together", () => call("together", together))}
      {button("delete", "delete", () => call("delete", remove))}
      {button("delete-registering", "delete registering", () => call("pending", removeWhileRegistering))}
      {button("rejecting", "rejecting", () => call("rejecting", withoutStore))}
      {button("listen", "listen", listen)}
      {button("unlisten", "unlisten", unlisten)}
    </View>
  );
}
