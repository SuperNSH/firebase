import { mount, signal, Storage, Text, View } from "nsh";
import {
  getAuth,
  GoogleAuthProvider,
  linkWithPopup,
  reauthenticateWithRedirect,
  signInAnonymously,
  signInWithPopup,
  signInWithRedirect,
  type UserCredential,
} from "nsh-firebase/auth";
import { FirebaseError, initializeApp, demoOptions } from "nsh-firebase/core";

const line = signal("running");
const auth = getAuth(initializeApp(demoOptions()));
const google = () => new GoogleAuthProvider().addScope("email").setCustomParameters({ prompt: "select_account" });

const shape = (result: UserCredential) => ({
  uid: result.user.uid,
  operation: result.operationType,
  provider: result.providerId,
});

async function codeOf(work: Promise<unknown>): Promise<string> {
  try {
    await work;
    return "resolved";
  } catch (error) {
    return error instanceof FirebaseError ? error.code : String(error);
  }
}

const scenarios: Record<string, () => Promise<unknown>> = {
  async signIn() {
    return shape(await signInWithPopup(auth, google()));
  },

  async redirect() {
    return shape(await signInWithRedirect(auth, google()));
  },

  async link() {
    const { user } = await signInAnonymously(auth);
    return shape(await linkWithPopup(user, google()));
  },

  async reauthenticate() {
    const { user } = await signInWithPopup(auth, google());
    return shape(await reauthenticateWithRedirect(user, google()));
  },

  async secondary() {
    const second = initializeApp({ ...demoOptions(), apiKey: "demo-nsh-second-api-key" }, "second");
    return shape(await signInWithPopup(getAuth(second), google()));
  },

  async refused() {
    return codeOf(signInWithPopup(auth, google()));
  },
};

mount(() => (
  <View class="flex-1">
    <Text testID="line">{line()}</Text>
  </View>
));

void (async () => {
  const name = (await Storage.getItem("scenario")) ?? "";
  try {
    line.set(`done ${JSON.stringify((await scenarios[name]()) ?? null)}`);
  } catch (error) {
    line.set(`failed ${error instanceof Error ? error.message : String(error)}`);
  }
})();
