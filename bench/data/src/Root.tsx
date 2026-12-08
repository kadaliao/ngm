import { Composition, staticFile } from "remotion";
import { Chart, type ChartProps } from "./Chart";
import { Families } from "./Families";

type Data = { title: string; seconds: number; bars: ChartProps["bars"] };

export const Root = () => (
  <>
    <Composition
      id="Chart"
      component={Chart}
      width={1280}
      height={720}
      fps={30}
      durationInFrames={1}
      defaultProps={{ title: "", bars: [] } as ChartProps}
      calculateMetadata={async ({ props }) => {
        const data: Data = await fetch(staticFile("data.json")).then((r) => r.json());
        return { durationInFrames: Math.round(data.seconds * 30), props: { ...props, title: data.title, bars: data.bars } };
      }}
    />
    <Composition
      id="Lazy"
      lazyComponent={() => import("./Chart")}
      width={640}
      height={360}
      fps={30}
      durationInFrames={30}
      defaultProps={{ title: "Lazy", bars: [{ label: "A", value: 30, color: "#888" }] }}
    />
    <Composition id="Families" component={Families} width={1280} height={720} fps={30} durationInFrames={1} />
  </>
);
