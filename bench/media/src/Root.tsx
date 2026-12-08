import { Composition } from "remotion";
import { Media } from "./Media";

export const Root = () => <Composition id="Media" component={Media} width={1280} height={720} fps={30} durationInFrames={150} />;
