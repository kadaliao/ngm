import "./index.css";
import { Composition } from "remotion";
import { Showcase } from "./Showcase";

export const Root = () => (
  <>
    <Composition id="Showcase" component={Showcase} durationInFrames={120} fps={30} width={1280} height={720} />
  </>
);
