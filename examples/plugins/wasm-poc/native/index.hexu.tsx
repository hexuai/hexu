// Native UI baseline for the build and size comparison.
import { Button, Column, Text, useState, type HexuUi } from "hexu/plugin";

function Counter() {
  const [count, setCount] = useState(0);
  return (
    <Column>
      <Text>{`Count: ${count}`}</Text>
      <Button label="Add one" disabled={count === 4294967295} onPress={() => setCount(count + 1)} />
    </Column>
  );
}

export default function contribute(ui: HexuUi) {
  ui.page({ id: "counter", title: "Counter", Component: Counter });
}
