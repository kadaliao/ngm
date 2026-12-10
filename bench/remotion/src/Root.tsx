import { Composition } from "remotion";
import { Cards } from "./Cards";
import { Clipping } from "./Clipping";
import { Transforms } from "./Transforms";
import { Borders } from "./Borders";
import { Breaks } from "./Breaks";
import { Generated } from "./Generated";
import { Lists } from "./Lists";
import { Patterns } from "./Patterns";
import { Vertical } from "./Vertical";
import { Punctuation } from "./Punctuation";
import { Fallback } from "./Fallback";
import { CanvasImages } from "./CanvasImages";
import { CanvasFilters } from "./CanvasFilters";
import { CanvasShadows } from "./CanvasShadows";
import { CanvasPatterns } from "./CanvasPatterns";
import { Grids } from "./Grids";
import { Leading } from "./Leading";
import { Perspective } from "./Perspective";
import { Stage } from "./Stage";
import { Canvas } from "./Canvas";
import { CanvasText } from "./CanvasText";
import { Pictures } from "./Pictures";
import { Vectors } from "./Vectors";
import { Motifs } from "./Motifs";
import { Scenes } from "./Scenes";
import { Grain } from "./Grain";
import { Tiles } from "./Tiles";
import { Filtered } from "./Filtered";
import { Transfers } from "./Transfers";
import { Morphology } from "./Morphology";
import { Tspans } from "./Tspans";
import { Chains } from "./Chains";
import { Stacked } from "./Stacked";
import { CanvasStroke } from "./CanvasStroke";
import { Counters } from "./Counters";
import { Inner } from "./Inner";
import { Markers } from "./Markers";
import { FirstLetter } from "./FirstLetter";
import { Lighting } from "./Lighting";
import { Displaced } from "./Displaced";
import { Unscaled } from "./Unscaled";
import { Blended } from "./Blended";
import { Shaped } from "./Shaped";
import { Animations } from "./Animations";
import { Tables } from "./Tables";
import { Limits } from "./Limits";
import { Badges } from "./Badges";
import { Layers } from "./Layers";
import { Glass } from "./Glass";
import { Floats } from "./Floats";
import { CanvasPixels } from "./CanvasPixels";
import { Hyphens } from "./Hyphens";
import { Columns } from "./Columns";
import { Numbering } from "./Numbering";
import { Lottie } from "./Lottie";
import { Decorations } from "./Decorations";
import { Compositing } from "./Compositing";
import { Dense } from "./Dense";
import { Features } from "./Features";
import { Positioning } from "./Positioning";
import { Typography } from "./Typography";

export const Root = () => (
  <>
    <Composition id="Cards" component={Cards} durationInFrames={600} fps={30} width={1920} height={1080} />
    <Composition id="Dense" component={Dense} durationInFrames={600} fps={30} width={1920} height={1080} />
    <Composition id="Features" component={Features} durationInFrames={90} fps={30} width={1920} height={1080} />
    <Composition id="Compositing" component={Compositing} durationInFrames={90} fps={30} width={1920} height={1080} />
    <Composition id="Positioning" component={Positioning} durationInFrames={90} fps={30} width={1920} height={1080} />
    <Composition id="Clipping" component={Clipping} durationInFrames={90} fps={30} width={1920} height={1080} />
    <Composition id="Transforms" component={Transforms} durationInFrames={90} fps={30} width={1920} height={1080} />
    <Composition id="Borders" component={Borders} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Breaks" component={Breaks} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Grids" component={Grids} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Perspective" component={Perspective} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Generated" component={Generated} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Lists" component={Lists} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Patterns" component={Patterns} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Vertical" component={Vertical} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Punctuation" component={Punctuation} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Fallback" component={Fallback} durationInFrames={30} fps={30} width={1600} height={720} />
    <Composition id="CanvasImages" component={CanvasImages} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="CanvasFilters" component={CanvasFilters} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="CanvasShadows" component={CanvasShadows} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="CanvasPatterns" component={CanvasPatterns} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Leading" component={Leading} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Stage" component={Stage} durationInFrames={30} fps={30} width={640} height={360} />
    <Composition id="Canvas" component={Canvas} durationInFrames={60} fps={30} width={1920} height={1080} />
    <Composition id="CanvasText" component={CanvasText} durationInFrames={60} fps={30} width={1920} height={1080} />
    <Composition id="Pictures" component={Pictures} durationInFrames={60} fps={30} width={1920} height={1080} />
    <Composition id="Vectors" component={Vectors} durationInFrames={60} fps={30} width={1920} height={1080} />
    <Composition id="Motifs" component={Motifs} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Scenes" component={Scenes} durationInFrames={60} fps={30} width={1920} height={1080} />
    <Composition id="Grain" component={Grain} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Tiles" component={Tiles} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Filtered" component={Filtered} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Transfers" component={Transfers} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Morphology" component={Morphology} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Tspans" component={Tspans} durationInFrames={30} fps={30} width={1280} height={480} />
    <Composition id="Chains" component={Chains} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Stacked" component={Stacked} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="CanvasStroke" component={CanvasStroke} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Counters" component={Counters} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Inner" component={Inner} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Markers" component={Markers} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="FirstLetter" component={FirstLetter} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Lighting" component={Lighting} durationInFrames={30} fps={30} width={1280} height={720} />
    <Composition id="Displaced" component={Displaced} durationInFrames={30} fps={30} width={1280} height={940} />
    <Composition id="Unscaled" component={Unscaled} durationInFrames={30} fps={30} width={1280} height={520} />
    <Composition id="Blended" component={Blended} durationInFrames={30} fps={30} width={1240} height={460} />
    <Composition id="Shaped" component={Shaped} durationInFrames={30} fps={30} width={1240} height={460} />
    <Composition id="Animations" component={Animations} durationInFrames={30} fps={30} width={1240} height={720} />
    <Composition id="Tables" component={Tables} durationInFrames={30} fps={30} width={1240} height={720} />
    <Composition id="Limits" component={Limits} durationInFrames={30} fps={30} width={1200} height={660} />
    <Composition id="Badges" component={Badges} durationInFrames={30} fps={30} width={1920} height={1080} />
      <Composition id="Layers" component={Layers} durationInFrames={30} fps={30} width={1920} height={1080} />
      <Composition id="Glass" component={Glass} durationInFrames={30} fps={30} width={1920} height={1080} />
      <Composition id="Floats" component={Floats} durationInFrames={30} fps={30} width={1920} height={1080} />
      <Composition id="CanvasPixels" component={CanvasPixels} durationInFrames={30} fps={30} width={1920} height={1080} />
      <Composition id="Hyphens" component={Hyphens} durationInFrames={30} fps={30} width={1920} height={1360} />
      <Composition id="Columns" component={Columns} durationInFrames={30} fps={30} width={1920} height={2120} />
    <Composition id="Numbering" component={Numbering} durationInFrames={30} fps={30} width={1680} height={600} />
    <Composition id="Lottie" component={Lottie} durationInFrames={90} fps={30} width={1280} height={720} />
    <Composition id="Decorations" component={Decorations} durationInFrames={30} fps={30} width={1920} height={1080} />
    <Composition id="Typography" component={Typography} durationInFrames={90} fps={30} width={1920} height={1080} />
  </>
);
