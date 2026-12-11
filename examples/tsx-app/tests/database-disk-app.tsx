import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getDatabase, goOffline, onValue, ref, set, setPersistenceEnabled } from "nsh-firebase/database";

export function DatabaseDiskApp() {
  const db = getDatabase(initializeApp(demoOptions()));
  const place = ref(db, "disk");
  const line = signal("idle");

  const start = async (): Promise<void> => {
    await setPersistenceEnabled(db, true);
    goOffline(db);
    onValue(place, (snapshot) => line.set(JSON.stringify(snapshot.val())));
  };

  const write = async (): Promise<void> => {
    await start();
    set(place, { a: 1 }).catch(() => {});
  };

  const forget = async (): Promise<void> => {
    await setPersistenceEnabled(db, false);
    line.set("forgotten");
  };

  return (
    <View>
      <Text>{`value: ${line()}`}</Text>
      <View role="button" testID="write" onPress={() => void write()}>
        <Text>write</Text>
      </View>
      <View role="button" testID="read" onPress={() => void start()}>
        <Text>read</Text>
      </View>
      <View role="button" testID="forget" onPress={() => void forget()}>
        <Text>forget</Text>
      </View>
    </View>
  );
}

mount(DatabaseDiskApp);
