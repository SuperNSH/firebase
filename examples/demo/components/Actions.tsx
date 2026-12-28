import { Scroll, Text, View, signal } from "nsh";
import { Button } from "../ui/button";

export interface Action {
  id: string;
  label: string;
  run: () => string | Promise<string>;
}

function explain(error: unknown): string {
  const { code, message } = error as { code?: string; message?: string };
  return code ? `${code}: ${message}` : (message ?? "unknown error");
}

export function Actions(props: { id: string; idle: string; actions: Action[] }) {
  const status = signal<string | null>(null);
  const press = (action: Action) => {
    status.set("Working…");
    void Promise.resolve()
      .then(action.run)
      .then(
        (text) => status.set(text),
        (error: unknown) => status.set(explain(error)),
      );
  };

  return (
    <Scroll class="flex-1 bg-background">
      <View class="gap-3 p-4 pb-[env(safe-area-inset-bottom)]">
        <Text class="text-sm text-muted-foreground" testID={`${props.id}-status`}>
          {status() ?? props.idle}
        </Text>
        <Each of={props.actions} key={(action) => action.id}>
          {(action) => (
            <Button
              variant="outline"
              testID={`${props.id}-${action().id}`}
              accessibilityLabel={action().label}
              onPress={() => press(action())}
            >
              <Text class="text-sm font-medium text-foreground">{action().label}</Text>
            </Button>
          )}
        </Each>
      </View>
    </Scroll>
  );
}
