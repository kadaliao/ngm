<h1 align="center">ngm</h1>

<p align="center">
  <b>用 React 和 CSS 写视频，在 GPU 上渲染，不开浏览器。</b><br>
  像写网页一样写视频（React 组件、CSS、SVG、canvas），每一帧是帧号的函数。ngm 的渲染速度是调到最快的 Remotion 的两到四倍，出一帧只要 0.1 秒，只需一个 25 MB 的可执行文件。用 Remotion 的 API 写的视频也能渲。
</p>

<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

<p align="center">
  <img src="docs/images/hero.png" alt="同一帧画面，左边由 Remotion 在 headless Chromium 中渲染，右边由 ngm 渲染：深色标题页和三张功能卡片" width="100%">
</p>
<p align="center"><sub>一个照 Remotion 模板搭的 Tailwind 4 项目（<a href="bench/tailwind">bench/tailwind</a>）中的一帧。左半边是 Remotion 在 headless Chromium 里渲染的，右半边是 ngm 渲染的。</sub></p>

```tsx
import { AbsoluteFill, Composition, interpolate, registerRoot, useCurrentFrame } from "ngm";

const Title = () => {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ background: "#0b1023", justifyContent: "center", alignItems: "center" }}>
      <h1 style={{ color: "white", font: "800 120px system-ui", opacity: interpolate(frame, [0, 30], [0, 1]) }}>
        Hello
      </h1>
    </AbsoluteFill>
  );
};

registerRoot(() => <Composition id="Title" component={Title} width={1920} height={1080} fps={30} durationInFrames={90} />);
```

```sh
ngm render title.tsx         # 输出到 out/Title.mp4
ngm preview title.tsx        # 在浏览器里拖着看；存盘就重画
```

## 为什么用 ngm

- **快。** 整段视频的渲染速度是调到最快的 Remotion 的 2.3 到 3.9 倍，是 Remotion 默认设置的 7 到 8.5 倍；用 ngm 自己的绘图 API 写的场景是 3.6 到 3.9 倍。
- **0.1 秒出一帧。** Remotion 光启动浏览器就要 2.2 秒。改完马上就能看任意一帧：AI agent 每写完一个场景都来得及看一眼，你自己拖预览时，存盘就重画。
- **像写网页一样写。** React 19，CSS 文件和 CSS Modules，Tailwind 3 和 4，npm 包，Web 字体和 Google Fonts，SVG，`<canvas>`，视频和音频：都是网页上熟悉的写法。时间就是帧号：`useCurrentFrame()`、`interpolate()`、`spring()`、`<Sequence>`。
- **画得和浏览器一样。** 排版、文字、字体、颜色、视频、动画都和 Chromium 画的一样；用 41 个测试合成和 Chromium 的渲染（经 Remotion 渲出）对照，专门查错位、缺东西、颜色不对。但不追求逐像素一致：差一个色阶（满分 255）就能快不少的地方，ngm 选快。
- **AI 写的片子能直接渲。** agent 本来就会这种写法：让 AI 照几行字的需求从零写了 48 个视频，48 个都原样渲了出来，看起来也对。ngm 自带[一份 skill](#和-ai-agent-一起用)，告诉 agent 怎么渲染、怎么检查自己写的东西。
- **Remotion 的 API 也能用。** ngm 的帧接口就是 Remotion 的核心 API，`import { … } from "remotion"` 也能拿到，所以给 Remotion 写的视频只要不超出这些，原样就能渲。ngm 不再往下跟 Remotion：它的其他包里 ngm 只有三个（见[暂不支持](#暂不支持)）。
- **省机器。** 绘制、特效和颜色转换都在 GPU 上做，帧不经拷贝直接交给硬件编码器。用硬件编码器渲染 20 秒 1080p 只花 2 到 7 秒 CPU 时间，同样设置下调优后的 Remotion 要 23 到 30 秒；内存只要它的三分之一到七分之一。渲染时可以照常干活，也可以同时渲染好几个视频。
- **一个文件。** 一个 25 MB 的可执行文件，Remotion 则要 700 多 MB 的 `node_modules`，里面带着一个浏览器。
- **不会悄悄画错。** 暂时画不了的东西，渲染会停下并报错，指出是哪个属性、哪个值、哪个元素。字体拿不到就报错，不会换成别的字体凑合。
- **开源。** MIT 或 Apache-2.0，谁都能用。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/speed-dark.zh-CN.svg">
    <img src="docs/images/speed.zh-CN.svg" alt="用 x264 渲染 20 秒 1080p 视频的耗时。轻场景：ngm 渲染 Remotion 项目 2.1 秒，ngm 绘图 API 2.1 秒，调优后的 Remotion 8.1 秒，默认设置的 Remotion 14.8 秒。重场景：分别是 4.1、3.1、11.3 和 34.9 秒。" width="760">
  </picture>
</p>

| 重场景，20 秒 1080p | ngm | Remotion（调优） |
|---|---:|---:|
| 渲染耗时，x264 | **4.1 秒** | 11.3 秒 |
| CPU 时间，硬件编码 | **6.6 秒** | 30.1 秒 |
| 内存峰值，硬件编码 | **0.4 GB** | 3.3 GB |
| 单独一帧 | **0.1 秒** | 2.2 秒 |
| 安装内容 | **一个 25 MB 的文件** | 700 多 MB |

两边渲染的是同一个项目，没做任何改动。测试机是基础款 Apple M2，测法和全部数字见[性能对比](docs/benchmark.zh-CN.md)。

## 能画什么

<p align="center">
  <img src="docs/images/gallery.jpg" alt="ngm 渲染的九帧画面：Tailwind 标题页；全屏模糊下的 24 张阴影卡片；Google Fonts 和中文；混合模式、蒙版和渐变；3D 透视的盒子；文字效果；canvas 绘图；中日文竖排；按数据画的柱状图" width="100%">
</p>
<p align="center"><sub>都由 ngm 从 <a href="bench">bench/</a> 里的 Remotion 项目渲染，每张都和 Remotion 的渲染结果对比过。从左到右：Tailwind 4 加 lucide-react · 全屏模糊下的阴影卡片 · Google Fonts 和中文 · 混合模式、蒙版、渐变 · 3D 透视 · 文字效果 · canvas · 中日文竖排 · 按数据画的图表。</sub></p>

| | |
|---|---|
| **帧和时间** | `useCurrentFrame`、`useVideoConfig`、`interpolate`、`spring`、`Sequence`、`Series`、`Loop`、`AbsoluteFill`、`Interactive`、`Track`、`TransitionSeries`、`Img`、`Video`、`OffthreadVideo`、`Audio`、`staticFile`、带 `calculateMetadata` 的 `Composition`、`delayRender` 等，用法和 Remotion 一样（[完整列表](docs/guide.zh-CN.md#可以导入什么)） |
| **样式** | CSS 文件和 CSS Modules、行内样式、Tailwind 3 和 4（用项目自己装的那份）、选择器、`@layer`、`@media`、嵌套、自定义属性 |
| **布局** | block、flexbox、grid（含命名区域）、定位和 `z-index`、浮动、多栏、文字行里的行内盒子、竖排 |
| **文字** | Web 字体、Google Fonts、`@remotion/google-fonts`，字体回退和断行都和 Chromium 一致，`text-wrap: balance`、文字装饰线、文字阴影、可变字体，中文和日文（标点挤压、竖排） |
| **特效** | 2D 和 3D 变换、透视和 `preserve-3d`、滤镜和背景滤镜、混合模式、`clip-path`、蒙版、任意色彩空间的渐变、阴影 |
| **图片和媒体** | PNG、JPEG、WebP、GIF、AVIF、SVG 文件；视频（H.264、HEVC、ProRes、VP8、VP9、AV1），颜色和 Remotion 一致；声音混成 AAC |
| **输出** | H.264 和 HEVC 的 MP4、ProRes MOV、GIF、PNG 帧；透明的可以是 ProRes 4444、带 alpha 的 HEVC、GIF 或 PNG（`--transparent`）（[详见](docs/guide.zh-CN.md#输出)） |
| **图形** | 内联 SVG（渐变、图案、裁剪路径、蒙版、滤镜、噪声、文字），`<canvas>` 2D（路径、文字、图片、视频帧、滤镜、阴影、图案） |
| **代码和数据** | TypeScript、npm 包、`tsconfig` 路径别名、`fetch`、计时器、78 种语言区域的 `Intl` |

逐项细节和对应的测试见[支持范围](docs/support.zh-CN.md)。

## 快速上手

需要一台 Apple 芯片的 Mac，系统是 macOS 26 或更新的版本。

```sh
brew install kadaliao/tap/ngm
```

想自己编译，见[使用指南](docs/guide.zh-CN.md#安装)。试一下：

```sh
curl -O https://raw.githubusercontent.com/kadaliao/ngm/main/examples/hello.tsx
ngm render hello.tsx -o hello.mp4         # 3 秒 1080p，大约 1 秒渲染完
ngm still hello.tsx --time 1.5 -o hello.png
```

已经有 Remotion 项目？先 `npm install`，再把 `npx remotion` 换成 `ngm`：

| Remotion | ngm |
|---|---|
| `npx remotion studio` | `ngm preview` |
| `npx remotion render MyComp` | `ngm render MyComp`（输出到 `out/MyComp.mp4`） |
| `npx remotion render MyComp out.mp4 --props='{"title":"Hi"}'` | `ngm render MyComp out.mp4 --props '{"title":"Hi"}'` |
| `npx remotion still MyComp --frame=30` | `ngm still MyComp --frame 30`（输出到 `out/MyComp.png`） |

ngm 找入口文件的方式和 Remotion 一样（`package.json` 的 scripts、`remotion.config.ts`
里的 `setEntryPoint`，或者 `src/index.ts`）。不指定合成时，渲染第一个。

`ngm preview` 会在浏览器里打开一个页面：选合成、拖动和播放、改 props、直接渲染。保存文件后画面自动刷新，出错时显示报错对应的源码行。

<details>
<summary><b>渲染选项</b></summary>

| 选项 | |
|---|---|
| `--encoder hybrid\|hardware\|x264` | 编码器：两个同时用（默认）、只用 VideoToolbox，或只用 x264 |
| `--crf N`、`--preset NAME` | x264 的画质（默认 18）和速度（默认 `veryfast`） |
| `--bitrate MBPS` | 硬件编码器的码率（1080p30 默认 12，按尺寸和帧率换算） |
| `--workers N` | 画帧线程数（默认 3） |
| `--chunk N` | 每段多少帧，每段从关键帧开始（默认 60） |
| `--props JSON\|FILE` | 输入的 props，覆盖合成的 `defaultProps` |
| `--exact` | 颜色滤镜和渐变照 Chromium 的画法画，和 Remotion 的画面更接近一点，但更慢（见[使用指南](docs/guide.zh-CN.md#命令)） |
| `-o PATH` | 视频或图片输出到哪里 |

</details>

其余内容见[使用指南](docs/guide.zh-CN.md)：素材、字体、视频、数据，以及 ngm 自己的绘图 API。

## 和 AI agent 一起用

```sh
npx skills add kadaliao/ngm
```

这条命令把 [ngm 的 skill](skills/ngm/SKILL.md) 装给 Claude Code、Codex、Cursor 等 agent。片子用 React 和 CSS 写，帧接口是 agent 本来就会的那套，其余的由这份 skill 告诉 agent：用哪些命令；每写完一个场景先渲一帧看一眼（0.1 秒）再往下写；遇到 ngm 会停下的少数写法该换成什么。报错会指出是哪个属性、哪个值、哪个元素，agent 自己就能改。

## 暂不支持

- **只支持 Apple 芯片的 macOS。** 还不能输出 WebM（VP8、VP9）和 AV1。
- 下面这些还画不了，遇到时渲染会停下并报错：`subgrid`；WebGL 和
  three.js。Lottie 可以用 lottie-web 播放（见[使用指南](docs/guide.zh-CN.md#lottie)）。
- ngm 保留 Remotion 的核心 API，不跟 Remotion 的其余部分：`@remotion/*` 包里只有 `@remotion/transitions`、`@remotion/google-fonts` 和 `@remotion/fonts`（ngm 自己实现的版本，见下文），也不会再加别的，导入其他的会报错。现有的 Remotion 项目大多卡在这里：2026 年 12 月试了 30 个公开项目（每个渲两帧），16 个原样能渲，其余的多数导入了 `paths`、`three`、`media-utils`、`noise` 等 ngm 没有的包。
- WebM、MKV、Ogg、Opus、FLAC 文件需要装 ffmpeg（`brew install ffmpeg`）。MP4、MOV、M4A、MP3、WAV、AAC 不需要。

ngm 从不运行 Remotion 的代码。Remotion 和它的 `@remotion/*` 包用的是 Remotion
License，不是开源许可证。`"remotion"` 和上面三个包解析到的都是 ngm 自己照 Remotion
公开文档写的实现，即使项目里装了原版也一样。

## 原理

基于浏览器的渲染器，每一帧都要在 headless Chromium 里排一遍网页、截图，再把像素交给另一个进程里的编码器。ngm 保留了写视频的方式（React 组件，每一帧是帧号的函数），其余都在一个进程里完成：

```
你的 .tsx ─► QuickJS + React 19 ─► 元素 ─► CSS 层叠、布局（Taffy）、排版（parley）
          ─► 绘制列表 ─► Vello 在 GPU 上绘制，特效用 compute pass
          ─► 在 GPU 上转成 NV12 / I420 ─► VideoToolbox 和 x264 同时编码 ─► MP4
```

- 多个线程并行画帧，每个线程有自己的一份合成（一个 QuickJS 实例启动约 2 毫秒）。
- 绘制、特效和颜色转换都在 GPU 上做，帧直接写进硬件编码器的缓冲区，不经过拷贝，所以
  CPU 几乎闲着。
- 视频切成若干段，硬件编码器和 x264 谁空下来谁接着编。
- 大半径的模糊和阴影在缩小的分辨率上计算，尺寸校正并进卷积核（误差最多 2/255），比全尺寸算便宜 20 倍以上。
- Chromium 有自己特别做法的地方（行高怎么取整、字形怎么栅格化、渐变怎么抖动、视频颜色怎么转换），ngm 都对着它实测过，做法保持一致。

## 文档

| | |
|---|---|
| [使用指南](docs/guide.zh-CN.md) | 安装、命令、入口文件、预览、素材、字体、视频、数据、`ngm/draw` API |
| [给 AI agent 的 skill](skills/ngm/SKILL.md)（英文） | 用 ngm 渲染和检查视频，以及会让渲染停下的写法该换成什么 |
| [支持范围](docs/support.zh-CN.md) | CSS、SVG、canvas 和媒体的逐项细节，每项对应的测试，以及哪些情况会中止渲染 |
| [性能对比](docs/benchmark.zh-CN.md) | 和 Remotion 比速度、CPU、内存、画质；怎么测的；怎么自己跑 |
| [开发说明](docs/DEVELOPING.zh-CN.md) | 代码结构、构建、和 Chromium 对照检查 |

英文版：[Guide](docs/guide.md) · [What's supported](docs/support.md) ·
[Benchmark](docs/benchmark.md) · [Developing](docs/DEVELOPING.md)。

## 许可证

ngm 采用 [Apache License 2.0](LICENSE-APACHE) 或 [MIT](LICENSE-MIT) 双许可，任选其一。

运行时内嵌了 [React](https://react.dev) 和 react-reconciler（MIT，Copyright (c)
Meta Platforms, Inc. and affiliates），它们的许可声明保留在打包后的运行时里（`crates/ngm/src/script/runtime.js`）。

默认构建会链接 [x264](https://www.videolan.org/developers/x264.html)，它是
GPL-2.0-or-later，所以带 `x264` 特性（默认开启）构建出的程序整体受 GPL 约束。发布页上的
预编译程序（Homebrew 装的就是它）就是这样构建的，x264 的源码放在同一个发布页上，各项许可见包里的
NOTICE.md。用 `cargo build --release --no-default-features` 构建则只用系统的硬件编码器，仍是
MIT 或 Apache-2.0。
