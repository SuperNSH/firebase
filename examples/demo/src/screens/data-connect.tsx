import { Actions } from "../../components/Actions";
import { demoDataConnect } from "../firebase";

export function DataConnectScreen() {
  const list = async () => {
    const { data } = await demoDataConnect().executeQuery<{ movies: unknown[] }>("ListMovies", { run: "" });
    return `${data.movies.length} movies`;
  };

  return <Actions id="dataconnect" idle="Not queried yet." actions={[{ id: "list", label: "List movies", run: list }]} />;
}
