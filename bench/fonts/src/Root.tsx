import { Composition } from "remotion";
import { Type } from "./Type";

export const Root = () => <Composition id="Type" component={Type} width={1280} height={720} fps={30} durationInFrames={90} />;
