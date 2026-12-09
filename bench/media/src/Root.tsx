import { Composition } from "remotion";
import { Frames } from "./Frames";
import { Media } from "./Media";

export const Root = () => (
  <>
    <Composition id="Media" component={Media} width={1280} height={720} fps={30} durationInFrames={150} />
    <Composition id="Frames" component={Frames} width={1280} height={720} fps={30} durationInFrames={60} />
  </>
);
