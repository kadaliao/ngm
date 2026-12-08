import { Composition } from "remotion";
import { Cards } from "./Cards";
import { Dense } from "./Dense";

export const Root = () => (
  <>
    <Composition id="Cards" component={Cards} durationInFrames={600} fps={30} width={1920} height={1080} />
    <Composition id="Dense" component={Dense} durationInFrames={600} fps={30} width={1920} height={1080} />
  </>
);
