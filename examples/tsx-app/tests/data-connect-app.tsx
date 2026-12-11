import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { connectDataConnectEmulator, getDataConnect, type DataConnectError } from "nsh-firebase/data-connect";

interface Movies {
  movies: { title: string; rating: number | null; note: unknown; seenAt: string | null }[];
}

const dataConnect = getDataConnect(
  { connector: "movies", location: "us-west2", service: "nsh" },
  initializeApp(demoOptions(), "data-connect-sandbox"),
);
connectDataConnectEmulator(dataConnect, "127.0.0.1", 19399);

const code = (error: DataConnectError) => error.code;

async function roundTrip(): Promise<string> {
  const run = `tsx${Date.now()}`;
  const note = { any: [1] };
  await dataConnect
    .mutation("AddMovie", { title: `${run}-1`, rating: 4.5, note, seenAt: "2024-02-29T12:30:45.5Z" })
    .execute();
  const list = dataConnect.query<Movies, { run: string }>("ListMovies", { run });
  const listed = (await list.execute()).data.movies.map(({ title, ...rest }) => [title.replace(run, "RUN"), rest.rating, rest.note, rest.seenAt]);
  const refused = await dataConnect.query("ListMoviesSignedIn").execute().then(String, code);
  const missing = await dataConnect.query("NoSuchQuery").execute().then(String, code);
  const id = `00000000-0000-4000-8000-${Date.now().toString(16).padStart(12, "0")}`;
  const twice = await dataConnect.mutation("AddMovieTwice", { id, title: `${run}-twice` }).execute().then(String, code);
  const live = await new Promise<number[]>((resolve, reject) => {
    const counts: number[] = [];
    const addSecond = async () => {
      await dataConnect.mutation("AddMovie", { title: `${run}-2` }).execute();
      await list.execute();
    };
    const stop = list.subscribe(({ data }) => {
      const count = data.movies.length;
      if (counts.at(-1) === count) return;
      counts.push(count);
      if (counts.length === 1) addSecond().catch(reject);
      if (counts.length < 2) return;
      stop();
      resolve(counts);
    }, reject);
  });
  return JSON.stringify({ listed, refused, missing, twice, live });
}

function DataConnectApp() {
  const line = signal("running");
  roundTrip().then(
    (summary) => line.set(summary),
    (error: DataConnectError) => line.set(`failed ${error.code}: ${error.message}`),
  );
  return (
    <View>
      <Text>{line()}</Text>
    </View>
  );
}

mount(DataConnectApp);
