import { Composition } from "remotion";
import { Cards } from "./Cards";
import { Compositing } from "./Compositing";
import { Dense } from "./Dense";
import { Features } from "./Features";

export const Root = () => (
  <>
    <Composition id="Cards" component={Cards} durationInFrames={600} fps={30} width={1920} height={1080} />
    <Composition id="Dense" component={Dense} durationInFrames={600} fps={30} width={1920} height={1080} />
    <Composition id="Features" component={Features} durationInFrames={90} fps={30} width={1920} height={1080} />
    <Composition id="Compositing" component={Compositing} durationInFrames={90} fps={30} width={1920} height={1080} />
  </>
);
