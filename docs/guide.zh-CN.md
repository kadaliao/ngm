# 使用指南

[English](guide.md) · **简体中文**

这里讲怎么安装、怎么运行 ngm，以及合成里能用哪些东西。CSS、SVG 和 canvas
各项功能的细节见[支持范围](support.zh-CN.md)。

视频就是 React 组件，像网页一样用 CSS 排版上色、用 SVG 和 canvas 作图，每一帧是帧号的函数。帧接口（`useCurrentFrame`、`interpolate`、`spring`、`<Sequence>`、`<Composition>`……）就是 Remotion 的核心 API，从 `"ngm"` 导入（写 `"remotion"` 也一样，是同一个模块）：人和 agent 本来就会写。除此之外 ngm 不跟 Remotion。

- [安装](#安装)
- [命令](#命令)
- [从 Remotion 迁移](#从-remotion-迁移)
- [和 AI agent 一起用](#和-ai-agent-一起用)
- [可以导入什么](#可以导入什么)
- [源文件 npm 包与样式](#源文件-npm-包与样式)
- [字体](#字体)
- [图片](#图片)
- [视频和声音](#视频和声音)
- [数据 fetch 与计时器](#数据-fetch-与计时器)
- [数字和日期](#数字和日期)
- [CSS 动画](#css-动画)
- [ref 和 effect](#ref-和-effect)
- [遇到不支持的内容时](#遇到不支持的内容时)
- [绘图 API ngm/draw](#绘图-api-ngmdraw)
- [环境变量](#环境变量)

## 安装

需要一台 Apple 芯片的 Mac，系统是 macOS 26 或更新的版本。

```sh
brew install kadaliao/tap/ngm
```

Homebrew 装的是发布版的预编译程序，只有一个 `ngm`，不依赖别的东西。
`brew upgrade ngm` 升级到下一个发布版。

想自己编译的话，需要较新的稳定版 [Rust](https://rustup.rs)：

```sh
brew install x264
git clone https://github.com/kadaliao/ngm && cd ngm
cargo build --release
```

编出来的程序是 `target/release/ngm`，只有这一个文件，不依赖别的东西。把它放进
PATH 里的任意目录即可，例如 `sudo cp target/release/ngm /usr/local/bin/`。

`cargo build --release --no-default-features` 编出的版本不带 x264，只用硬件编码器（也就不受
x264 的 GPL 约束，见 [README](../README.zh-CN.md#许可证)）。

渲染本身不需要 ffmpeg，ngm 也不自带。只有用到 WebM、MKV、Ogg、Opus 或 FLAC
文件的合成才需要它（`brew install ffmpeg`，或者把 `$NGM_FFMPEG` 设成某个 ffmpeg
程序）。没装的话，这类渲染会停下并报错，说明是哪个文件、该怎么装。MP4、MOV、M4A、MP3、WAV
和 AAC 由 macOS 解码。

## 命令

```
ngm render  [entry.tsx] [composition-id] [out.mp4 | .mov | .gif | frames/] [options]
ngm still   [entry.tsx] [composition-id] [out.png] [--frame N | --time SECONDS]
ngm preview [entry.tsx] [composition-id] [--port N] [--open no]
```

每一部分都可以省略：

- **入口文件**：注册合成的文件，和 Remotion 项目的一样（`registerRoot` 加
  `<Composition>`、`<Still>`、`<Folder>`），或者直接导出一个合成。不给时，ngm 按
  Remotion 的顺序去找：先看 `package.json` 的 scripts 里交给 `remotion` 的入口（`remotion
  studio src/video/index.ts`），再看 `remotion.config.ts` 设的入口（`Config.setEntryPoint`），最后是
  `src/index.ts`（或 `.tsx`、`.js`、`.jsx`；也会找 `src/remotion/` 和 `remotion/` 下面）。
- **合成 id**：选渲染哪个合成；不给就渲染第一个。
- **输出**：默认是项目里的 `out/<id>.mp4`（静帧是 `out/<id>.png`）。可以作为第三个参数给，也可以用
  `-o PATH`。视频是什么格式由路径决定（见[输出](#输出)）。

```sh
ngm render                                   # 第一个合成，输出到 out/<id>.mp4
ngm render Intro                             # 名为 "Intro" 的合成
ngm render src/index.ts Intro intro.mp4      # 三项都给
ngm render Intro --props '{"title": "Hi"}'   # props 写成 JSON……
ngm render Intro --props props.json          # ……或者从文件读
ngm still Intro --frame 30                   # 一帧，存成 PNG
ngm still Intro --time 1.5 -o cover.png
ngm render Title title.mov --transparent     # 带 alpha 的 ProRes 4444
ngm render Intro intro.gif                   # GIF 动图
ngm render Intro frames/                     # 每帧一张 PNG
ngm preview                                  # 在浏览器里打开预览页
```

选项写成 `--name value` 或 `--name=value` 都可以。

| 选项 | 适用命令 | |
|---|---|---|
| `--props JSON\|FILE` | 全部 | 输入的 props，覆盖合成的 `defaultProps` |
| `-o PATH` | render、still | 视频或图片的输出位置 |
| `--frame N`、`--time SECONDS` | still | 取哪一帧（默认 0） |
| `--exact` | 全部 | 颜色滤镜和渐变照 Chromium 的画法画，更慢（见下文） |
| `--transparent` | render、still | 画在透明底上：不画背景，保留 alpha（见[输出](#输出)） |
| `--codec h264\|hevc\|prores` | render | 视频的编码，路径允许不止一种时用（见[输出](#输出)） |
| `--encoder hybrid\|hardware\|x264` | render（H.264） | 由谁编码：两者同时（默认）、VideoToolbox，或 x264 |
| `--crf N` | render（H.264） | x264 的画质（默认 18，越小越好） |
| `--preset NAME` | render（H.264） | x264 的速度档（默认 `veryfast`） |
| `--bitrate MBPS` | render（H.264、HEVC） | 硬件编码器的码率（1080p30 时 H.264 默认 12，HEVC 默认 8，按尺寸和帧率换算） |
| `--workers N` | render | 画帧的线程数（默认 3） |
| `--chunk N` | render（H.264、HEVC） | 每段的帧数，每段从关键帧开始（默认 60） |
| `--port N` | preview | 端口（默认 3100，被占用就用下一个空闲的） |
| `--open no` | preview | 只打印地址，不打开浏览器 |

在终端里运行时，`render` 会显示已完成的帧数和预计剩余时间。任何偶数尺寸都能渲染（1080×1920
也行），帧率也不限（29.97 也行）。奇数尺寸会报错停下，因为 H.264 的 4:2:0 色度放不下。

`--encoder hybrid` 把视频切成若干段，每段从关键帧开始；硬件编码器和 x264 谁空下来谁就接下一整段，最后由
MP4 写入器按顺序拼回去。通常这样最快。`hardware` 几乎不占 CPU；`x264` 在同等画质下文件最小。

`--exact` 会把两样东西照 Chromium 较慢的办法画：带颜色滤镜（`filter: contrast(1.1)`、`saturate()`、`brightness()` 之类）的元素先单独画进一个 8 位图层，再在图层上做滤镜；每个渐变都按色标逐像素混色，再像 Skia 那样抖动。默认情况下，ngm 把颜色滤镜直接乘进元素画出的颜色里，渐变从沿途预先采好的颜色里取，有渐变的帧在写出时整帧抖动一次：这些地方会差一个色阶左右（满分 255），不会有东西错位或缺失；滤镜或渐变盖住整帧时要快得多（见[性能对比](benchmark.zh-CN.md#速度)）。ngm 不追求和 Remotion 逐像素一致，开不开它都一样；它只留给少数在意这一个色阶的场合。

### 输出

`render` 写出什么由路径决定；一种容器能装几种编码时，再看 `--codec`：

| 路径 | 内容 |
|---|---|
| `.mp4`（默认） | H.264，标记为 BT.709；合成里有声音时再带一条 AAC 音轨。加 `--codec hevc` 是 HEVC（同样的观感，文件小三分之一） |
| `.mov` | ProRes 422 HQ，带 AAC 音频，用于在 Final Cut、Premiere、DaVinci Resolve 里剪辑；加 `--codec hevc` 是 HEVC |
| `.gif` | 循环播放的 GIF 动图，没有声音 |
| 文件夹（以 `/` 结尾的路径） | 每帧一张 PNG，从 `0000.png` 起，没有声音 |

`--transparent` 把帧画在透明底上：不画合成的背景（没给就是黑色），页面没盖住的地方保持透明。要叠在素材上的字幕条、标题，照常写成一个不带背景的合成，然后：

| | 用途 | |
|---|---|---|
| `ngm render Title title.mov --transparent` | 剪辑 | ProRes 4444，alpha 是直通（straight）的（After Effects、DaVinci Resolve 之类问起时选 straight） |
| `ngm render Title title.mp4 --codec hevc --transparent` | Safari、苹果的应用 | 带 alpha 的 HEVC，颜色是预乘的（和苹果工具写出的一样） |
| `ngm render Title frames/ --transparent` | 任何地方 | PNG，直通 alpha |
| `ngm render Title title.gif --transparent` | | GIF，像素只有有和没有：覆盖超过一半的才画出来 |
| `ngm still Title --transparent` | | 一张 PNG 静帧 |

H.264 没有 alpha，`.mp4` 不加 `--codec hevc` 时和 `--transparent` 一起用会报错。Chrome 和 Firefox 播放透明视频要用 WebM（VP9），ngm 还不能写。

HEVC 和 ProRes 由 VideoToolbox 编码（都是硬件；ProRes 要 M1 Pro、M2 及以上）。ProRes 文件很大：1080p30 一分钟，422 HQ 约 1.7 GB，4444 约 2.5 GB。GIF 每帧 256 色（每帧单独算调色板，渐变会有色带），每秒最多 50 帧：超过时每两帧（或三帧……）取一帧。GIF 和 PNG 帧都出得慢，大部分 CPU 时间花在算颜色和压缩上。`--codec h264`、`hevc`、`prores` 和路径一致时照收，和 Remotion 的命令一样。

### 预览

`ngm preview` 在浏览器里打开一个页面（地址是 127.0.0.1，端口 3100 或下一个空闲端口），列出入口文件里的合成：

- 选一个合成，拖动或逐帧查看（方向键，按住 Shift 一次走十帧），按空格播放；
- 以 JSON 形式编辑它的 props；
- 把它渲染到项目里的 `out/<id>.mp4`。

预览页的帧和正式渲染用的是同一套代码，在 GPU 上一次画一帧（720p 一帧大约 10 ms）。代码读过的文件、样式表、`public/`
或 Tailwind 配置一有改动，页面就显示新代码画出的帧。出错时，页面上会显示错误以及对应的源码行。

## 从 Remotion 迁移

Remotion 项目不用改就能用 ngm 渲染，只要用到的东西 ngm 都支持。需要知道的几点：

- **命令一样，位置一样。** `ngm render`、`ngm still` 和 `ngm preview` 接受的参数和
  `npx remotion render`、`still`、`studio` 一样：入口文件、合成 id、输出位置、`--props`。`public/`
  里的文件就是 `staticFile()`，和 Remotion 相同。
- **`remotion.config.ts` 只读取 `setEntryPoint`。** 其他设置（编码格式、并发数、图片格式、webpack
  覆盖）属于 Remotion，对 ngm 不起作用。webpack 覆盖也用不着：Tailwind 和 `tsconfig.json`
  的 paths 不靠它们也能用。
- **`remotion` 是 ngm 自己实现的。** ngm 从不运行 Remotion 的代码（Remotion
  的许可证不是开源许可证）。`"remotion"`、`@remotion/transitions`、`@remotion/google-fonts` 和
  `@remotion/fonts` 都解析到 ngm 根据 Remotion 公开文档自己写的版本，即使项目里装了原包也一样。ngm 保留 Remotion 的核心 API，不再往下跟：其他
  `@remotion/*` 包（`media-utils`、`paths`、`shapes`、`three`、`lottie`……）一律报错，也不会再加；从 `"remotion"`
  导入 ngm 没有的名字也会报错（[清单见这里](#可以导入什么)）。
- **页面就是 Remotion 的页面。** 合成的子元素和在 Remotion 里一样排布：放在一个和视频一样大的纵向
  flex 容器里，作为 flex 项目（`<Sequence>` 的子元素则横向排，和 Remotion 一致）。盒子默认 `border-box`，和 Remotion 的页面一致。通用字体族用的是
  Remotion 所用 headless Chromium 的设置（sans-serif 是 Arial，serif 是 Times New
  Roman，monospace 是 Menlo），不是 Chrome 的。它也不认 `-apple-system`，会跳到字体列表的下一项：要用系统字体就写
  `system-ui` 或 `BlinkMacSystemFont`。
- **宁可报错，也不出错误的视频。** 遇到 Remotion 能画、ngm 暂时画不了的东西，ngm
  会停下来说明是什么（见[下文](#遇到不支持的内容时)）。

## 和 AI agent 一起用

agent 可以给 ngm 写视频，再用它渲染和检查。[ngm 的 skill](../skills/ngm/SKILL.md)（英文）告诉它怎么做：

```sh
npx skills add kadaliao/ngm     # 装给 Claude Code、Codex、Cursor 等
```

里面有命令；有让 ngm 对 agent 真正有用的那个习惯（每写完一个场景，用 `ngm still` 渲一帧，0.1
秒，看过图再往下写）；还有[会让渲染停下](support.zh-CN.md#哪些情况会停下渲染)的写法该换成什么。片子本身就是 React 和 CSS，
帧接口是 agent 本来就会的那套；Remotion 官方 skills 教 agent 写的东西（`Interactive`、时间属性、在 CSS
值之间 `interpolate()`、`@remotion/transitions`），ngm 也都能渲。

## 可以导入什么

| 模块 | |
|---|---|
| `"ngm"`（写 `"remotion"` 也一样） | `useCurrentFrame`、`useVideoConfig`、`interpolate`、`interpolateColors`、`spring`、`measureSpring`、`Easing`、`random`、`AbsoluteFill`、`Sequence`、`Series`、`Loop`、`Freeze`、`Track`、`Interactive`、`Img`、`Video`、`OffthreadVideo`、`Audio`、`staticFile`（`public/` 里的文件）、`registerRoot`、`Composition`（支持 `calculateMetadata` 和 `lazyComponent`）、`Still`、`Folder`、`getInputProps`、`delayRender`、`continueRender`、`cancelRender`、`useDelayRender`、`getRemotionEnvironment`、`useRemotionEnvironment`、`prefetch`、`VERSION`（项目里安装的 `remotion` 的版本） |
| `"@remotion/transitions"` | `TransitionSeries`（`.Sequence`、`.Transition`、`.Overlay`）、`linearTiming`、`springTiming`、`useTransitionProgress`；也可以用自己写的 timing 和 presentation |
| `"@remotion/transitions/<name>"` | 转场效果 `fade`、`slide`、`wipe`、`flip`、`clock-wipe`（导出 `clockWipe`）、`iris`、`none` |
| `"@remotion/google-fonts/<Name>"` | `loadFont`、`loadVariableFont`、`fontFamily`、`getInfo`；`getAvailableFonts` 从 `"@remotion/google-fonts"` 导入 |
| `"@remotion/fonts"` | `loadFont` |
| `"react"` | React 19，由运行时内置 |
| `"ngm/draw"` | 绘图 API（[见下文](#绘图-api-ngmdraw)） |
| 项目自己的文件 | `.ts`、`.tsx`、`.js`、`.jsx`、CSS、图片、视频、音频、字体、JSON |
| npm 包 | 来自项目的 `node_modules`（[见下文](#源文件-npm-包与样式)） |

从 `"remotion"` 导入了不在清单里的名字，渲染会停下并报错，指出是哪个文件、哪一行导入的。

这些接口支持的用法，都按 Remotion 文档的说明来：

- **时间属性**：`<Sequence>`、`<AbsoluteFill>`、`<Img>`、`<Track>`、`Interactive` 的各个元素，以及
  `Interactive.create()` 做出来的组件，都接受 `from`、`durationInFrames`、`trimBefore`、`playbackRate`、
  `loop`、`freeze`、`hidden`；`<Sequence>` 和 `<Track>` 还接受 `width`、`height`（内部
  `useVideoConfig()` 拿到的就是这两个值）；裁切用 `cropLeft`、`cropRight`、`cropTop`、`cropBottom`。
  `name`、`showInTimeline` 和 premount 系列属性是给 Remotion Studio 用的，渲染时不起作用。
- **`Interactive`**：HTML 和 SVG 元素（`Interactive.Div`、`Interactive.Svg`、`Interactive.Path`……），
  `Interactive.create()`（`layout` 为 `"none"` 或 `"absolute-fill"`），以及各个 schema 片段
  （`Interactive.baseSchema`、`transformSchema`……）。schema 是给 Studio 的控件用的，渲染时只要求它存在。
- **`interpolate()`**：数字、数字元组，以及 `scale`、`translate`、`rotate`、`transform-origin` 的 CSS
  值（`"0px 40px"`、`"1.2 1"`、`"45deg"`、`"left top"`）；`output: "perceptual-scale"`、`outputType`、
  每一段各用一个缓动函数、`posterize`、`"wrap"`；没法混合的值（其他字符串、布尔值）用 `Easing.step1`
  保持到下一个关键点。`Easing.spring()` 可以用，但不支持 `allowTail`。
- **转场**：`<TransitionSeries.Transition motionBlur>` 和上表以外的转场效果会让渲染停下并报错。自己写的
  presentation（`{ component, props }`）和在 Remotion 里一样用。

给编辑器和 `tsc` 用的类型：把 [`types/ngm.d.ts`](../types/ngm.d.ts) 复制到项目里，它声明了 `"ngm"` 和
`"ngm/draw"`（还要装 React 的类型：`npm i -D @types/react`）。Remotion 项目里用 `remotion` 包自带的类型就行。

## 源文件 npm 包与样式

**TypeScript 和 JSX** 在加载文件时编译（[oxc](https://oxc.rs)）。导入路径按 TypeScript
的规则解析：如果实际文件是 `util.ts`，`./util.js` 指的就是它。报错会指向你的源码，带行号、列号和前后几行代码。

**npm 包**从项目的 `node_modules` 导入，解析方式和面向浏览器的打包器一样：先看 `exports`
条件，再看 `browser`、`module`、`main`；包的 `browser` 字段把某些文件或模块换成别的（或换成空），也照办；包自己的
`#name` 导入（它的 `imports` 字段）同样认。ES
模块原样加载，CommonJS 模块通过 `require()` 加载。组件和工具类的包（lucide-react、clsx、tailwind-merge……）不用改就能用；依赖
DOM 布局、Node 或 WebGL 的包不行。

**路径别名**：会读取 `tsconfig.json`（或 `jsconfig.json`）里的 `paths`（比如
`"@/*": ["./src/*"]`，这在 Remotion 里要靠 webpack 覆盖才能用）、`extends` 和 `baseUrl`。

**CSS 文件**的导入方式和 Remotion 的 webpack 一样：`import "./index.css"` 应用这份样式表，`import
styles from "./x.module.css"` 得到类名。`<style>` 元素和内联样式也都算数。

**Tailwind**：样式表里有 `@import "tailwindcss"`（v4），或者项目里有 `tailwind.config.js`（v3）时，ngm
调用项目自己的 `tailwindcss`，根据合成文件里出现的类名生成样式表，效果和 `@remotion/tailwind-v4`
或 `@remotion/tailwind` 一样。v4 在 ngm 内部运行；v3 需要 Node。

层叠和绘制支持哪些 CSS，见[支持范围](support.zh-CN.md)。

## 字体

字体的加载方式和浏览器一样：

- 样式表或 `<style>` 元素里的 `@font-face`，字体文件可以放在旁边、放在 `public/`，也可以在网上；
- 代码里的 `FontFace` 和 `document.fonts.add()`；
- Google Fonts 的 CSS：在样式表或 `<style>` 元素里 `@import`，或者用 `<link rel="stylesheet" href="…">`
  引入。`<link>` 可以写在组件里，也可以由代码加到 `document.head`（它的 `load` 事件会触发，等它的
  `delayRender()` 能继续）；
- `@remotion/google-fonts/<Name>` 和 `@remotion/fonts`（ngm 自己的版本）。

支持 WOFF2、WOFF、TTF 和 OTF，也支持 `unicode-range`：只覆盖部分 Unicode 的字体文件，要等文字真用到其中的字符才下载（从
Google Fonts 加载中文字体只下几个文件，不会下一百个）。

第一次渲染用到网络字体时需要联网；下载的文件保存在 `~/Library/Caches/ngm`（或
`$NGM_CACHE`），之后离线也能渲染。**拿不到的字体会让渲染停下并报错**，不会让视频换成别的字体出来。

字体列表里没有任何一个字体包含的字符，会用 macOS 给 Chromium 的那个字体来显示（serif
字体下的中文用宋体，sans-serif 下用苹方，`system-ui` 下用 PingFang UI）。没装的字体族显示为
Times New Roman，和 Remotion 的 Chromium 一样。字体没有粗体或斜体时，会像 Chromium
那样生成伪粗体、伪斜体（`font-synthesis` 可以关掉）。

## 图片

支持 PNG、JPEG、WebP、GIF 和 AVIF，来源可以是 `staticFile()`、URL（下载一次后保存，和字体一样）、`data:`
URL，也可以作为文件导入：`import logo from "./logo.png"` 得到它的路径。缩放方式和 Chromium
一样：放大时用双线性插值；缩到一半或更小时，从逐次减半的副本里取最合适的一张，所以大图缩小显示时不会闪烁；设了
`image-rendering: pixelated` 时，每个像素画成一个方块。

`<img>` 里的 SVG 文件按矢量绘制，放多大都清晰。它是一份独立的文档，只受自己的 `<style>`
样式表影响，尺寸取自它的 `width` 和 `height`，由 `object-fit` 和 viewBox 决定怎么放进框里，和
Chromium 一致。作为 CSS 背景图或蒙版图（文件，或 `data:image/svg+xml` URL，图案和 Iconify
风格的图标常这么用）时，按 `background-size` 或 `mask-size` 给出的尺寸逐个平铺绘制。SVG
文件里有文字，或者 `<img>` 里的 SVG 只有 viewBox 又没给尺寸，渲染会停下并报错。

## 视频和声音

`<Video>` 和 `<OffthreadVideo>` 画出文件在当前帧对应时刻的画面，排版方式和 `<img>`
一样（`object-fit` 等属性都适用），默认像浏览器那样加黑边保持比例。取帧是精确的：显示的是在该时刻或之前开始的那一帧。

- `<OffthreadVideo>` 的帧和 Remotion 自己的进程给出的颜色逐像素一致；`<Video>` 的帧和
  Chromium 一致，包括色彩管理，误差在一个色阶以内（8 位 4:2:0 视频：H.264、HEVC、VP9）。位深更高、带
  alpha 或 HDR 的视频也很接近。
- `<Audio>` 和视频里的声音按 Remotion 的方式混成一条 AAC 音轨（单声道放到左右两边，各降 3 dB）。
- `trimBefore` / `trimAfter`（以及旧的 `startFrom` / `endAt`）、`playbackRate`、`loop`、`muted`
  和 `volume`（数字，或随帧变化的函数）都按 Remotion 文档的说明工作。播放速率不是 1 时，音调会随速度改变。
- `from`、`durationInFrames` 和 `hidden` 对视频和声音的作用，和对其他元素一样：
  `<Video from={30} trimBefore={60} durationInFrames={90}>` 从第 30 帧开始，播放文件的第 60 到 150 帧。
  要定格某一帧，把它放进 `<Freeze>`。播到文件结尾之后，视频停在最后一帧。
- 文件来源可以是 `staticFile()`、导入或 URL（下载一次，和字体一样）。
- MP4、MOV、M4A、MP3、WAV 和 AAC 由 macOS 解码（H.264、HEVC 和 ProRes
  走硬件解码）；WebM（VP8、VP9 和 AV1，支持 alpha）、MKV、Ogg、Opus 和 FLAC 由 ffmpeg 解码，用到这些格式需要自己安装 ffmpeg。

视频的帧也可以画到 `<canvas>` 上（用 `onVideoFrame`，或者把视频的 ref 交给 `drawImage`），见[支持范围](support.zh-CN.md#画布)。

## 数据 fetch 与计时器

加载数据和在网页里一样：

- `fetch()` 能读项目里的文件（`staticFile()` 给出的名字）和 URL；每个 GET 请求在一次渲染里只发一次。
- `calculateMetadata()` 可以根据数据设置时长、尺寸和 props。
- 组件可以在 effect 里加载数据，配合 `delayRender()`：这一帧会一直等到 `continueRender()`。

计时器用的是虚拟时间：一帧在等 `delayRender()` 时，会立刻按顺序执行它的 promise
回调和计时器（`setTimeout`、`setInterval`），所以 2 秒的 `setTimeout` 不花时间。某个句柄一直没有被
continue，超过 30 秒或已经没有可执行的东西时，渲染会停下并报错，报出它的标签。

`console.log` 等输出打印到终端。`TextEncoder`、`TextDecoder`、`atob` 和 `btoa` 也都能用。

## 数字和日期

数字和日期的格式和 Chromium 写出来的一样：`toLocaleString()`（数字和日期上的）、`toLocaleDateString()`、`toLocaleTimeString()`、`Intl.NumberFormat`（小数、百分比和货币；紧凑、科学和工程计数法；位数、舍入、分组和正负号）、`Intl.DateTimeFormat`（各个字段、`dateStyle`、`timeStyle`、12
小时和 24 小时制，时区可以是本机时区、UTC 或固定偏移）以及 `Intl.PluralRules`。

共 78 个区域设置：英语、德语、法语、西班牙语、意大利语、葡萄牙语、荷兰语、北欧诸语言、波兰语、捷克语、匈牙利语、罗马尼亚语、希腊语、俄语、乌克兰语、土耳其语、希伯来语、日语、中文、韩语、印尼语、马来语、越南语、印地语和阿拉伯语（拉丁数字），以及泰语的数字，并包括它们的常见地区。用到不支持的区域设置、选项或时区时，渲染会停下并说明原因，不会换一种写法把数字写出来。

## CSS 动画

`@keyframes` 和 `animation` 按视频的时钟走。动画的时间是元素所在 `<Sequence>` 开始以来的秒数，不在任何 `<Sequence>` 里时从视频开头算：30 fps 下第 45 帧就是动画开始后 1.5 秒，每次渲染、预览里都一样。所以 Tailwind 的 `animate-spin` 会转，用 `<Sequence from>` 就能让动画晚些开始：

```tsx
<Loader2 className="animate-spin" />    {/* 从第 0 帧开始转 */}
<Sequence from={30} layout="none">
  <Badge className="animate-pulse" />  {/* 第 30 帧开始闪 */}
</Sequence>
```

浏览器里关于时间的写法都有（延迟、次数、`alternate`、填充模式、`steps()` 和 `linear()`、每个关键帧各自的缓动），数值也按 CSS 的规则插值。`paused` 会把动画停在它的延迟处，配上 `animation-delay: -0.4s` 就是动画开始后 0.4 秒那一刻；`<Freeze>` 会和帧一起把它定住。只跟时间有关的东西用 CSS 动画；跟别的东西有关的值（props、数据、其他元素）用 `interpolate()`。

`transition` 在视频里不起作用：它在样式改变时才起作用，而样式是在帧与帧之间改变的。`animation-timeline`（滚动和视图时间线）和 `element.animate()` 会让渲染停下。

## ref 和 effect

元素的 ref 就是一个元素，和在网页里一样：effect 在它上面设的东西（`ref.current.style.filter
= …`、`style.setProperty()`、`textContent`、`setAttribute()`、`classList`）都会画出来，并一直保留，直到
React 改了同一项。effect 里设置的 state 在同一帧就会画出来，和 Chromium 的截图一致。

元素在哪、有多大，可以和在网页里一样读出来，数值和 Chromium 量的一致：`getBoundingClientRect()` 和 `getClientRects()`（单位是这一帧的像素，算上变换；行内元素给出它每一行的框）、`offsetLeft`、`offsetTop`、`offsetWidth`、`offsetHeight`、`offsetParent`、`clientWidth`、`clientHeight`、`scrollWidth`、`scrollHeight`。不显示的元素，框是空的。`ResizeObserver` 会在这一帧画出来之前拿到它观察的元素的尺寸，尺寸变了会再通知一次，所以按自己容器定大小的图表能用：

```tsx
const ref = useRef<HTMLDivElement>(null);
const [width, setWidth] = useState(0);
useEffect(() => {
  const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
  observer.observe(ref.current!);
  return () => observer.disconnect();
}, []);
return <div ref={ref} style={{ width: "60%" }}><Chart width={width} /></div>;
```

页面没变的时候，多次读取只排一次版；能用视频的宽高算出尺寸的地方，还是直接算。

页面的其他部分代码也能用，和库预期的一样：节点树（`children`、`parentNode`、`querySelector()`、`closest()`）、`getComputedStyle()`、和视频一样大并带 `matchMedia()` 的 `window`、portal，以及 CSS-in-JS 写进样式表的规则，所以 styled-components 和 emotion 能用。以字符串给出的 HTML（`dangerouslySetInnerHTML`）按浏览器的规则解析。详见[支持情况](support.zh-CN.md#代码里的页面)。

SVG 图形（`<path>`、`<circle>`、`<rect>`、`<line>`、`<polyline>`、`<polygon>`、`<ellipse>`）按它自己的几何来量：`getTotalLength()`、`getPointAtLength()` 和 `getBBox()` 都能用，所以可以把 `strokeDasharray` 设成线的长度，让线一点点画出来。以下情况会让渲染停下并报错：在页面里量 `<svg>` 里面的元素（对 `<rect>` 调 `getBoundingClientRect()`；改成量 `<svg>` 本身）、编组或文字的 `getBBox`、里面没有文字的行内元素、尺寸写成百分比或 `em` 的图形、`element.animate()` 和滚动。

## Lottie

Lottie 动画（After Effects 导出的、LottieFiles 上的）用 lottie-web 播放，让它停在当前帧：

```tsx
import lottie, { type AnimationItem } from "lottie-web";
import { useLayoutEffect, useRef } from "react";
import { staticFile, useCurrentFrame, useVideoConfig } from "remotion";
import data from "./confetti.json";

export const Confetti = () => {
  const ref = useRef<HTMLDivElement>(null);
  const anim = useRef<AnimationItem | null>(null);
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  useLayoutEffect(() => {
    anim.current = lottie.loadAnimation({
      container: ref.current!,
      renderer: "svg",
      autoplay: false,
      loop: false,
      animationData: data,
      assetsPath: staticFile("confetti/"), // 动画里的图片放在这里
    });
    return () => anim.current?.destroy();
  }, []);
  useLayoutEffect(() => {
    // 用毫秒定位，动画保持它自己的帧率。
    anim.current?.goToAndStop((frame / fps) * 1000);
  }, [frame, fps]);
  return <div ref={ref} style={{ width: 800, height: 600 }} />;
};
```

形状、渐变、修剪路径、重复器、遮罩、蒙版（包括反向和亮度蒙版）、图片、文字和表达式，都按 lottie-web 生成的样子画。它的 canvas 渲染器也能用，只是有些蒙版它会在裁剪区域里用 `source-out` 来画，遇到这种渲染会停下。动画里用到的字体要么是系统自带的，要么自己加载（见“字体”）。

## 遇到不支持的内容时

ngm 宁可停下来，也不交出一个和 Remotion 不一样的视频。判断标准是：**Remotion 的 Chromium
画这一帧会不会画得不一样？**

- Chromium 会丢掉的 CSS（拼错的值，比如 `display: flexx`，或者它不认识的函数），ngm
  也同样丢掉，从不报错：在 Remotion 里能渲染的项目，在 ngm 里也能渲染。
- 对视频画面没有影响的 CSS（`cursor`、`user-select`、`transition`）直接放过。
- 会改变画面、而 ngm 暂时画不了的 CSS，会让渲染停下并报错，指出属性、值和元素：

  ```
  ngm can't do `grid-template-columns: subgrid` yet, on <div class="card">
  ```

  Chromium 用系统外观绘制的元素（表单控件、自己没设背景或边框的 `<button>`）也一样。
- 拿不到的字体、读不了的图片或视频、一直没有 continue 的 `delayRender()`、抛出异常的组件：都会让渲染停下并报错，说明是什么、在哪里，并对应到你的源码。

## 绘图 API ngm/draw

不需要排版的时候，可以用 `"ngm/draw"`：它是一个从时间到图形的函数（类型声明在 `types/ngm.d.ts`）：

```ts
import { composition, group, rect, shadow, spring, text } from "ngm/draw";

export default composition({
  width: 1920, height: 1080, fps: 30, duration: 3, background: "#0b1023",
  render: (t) => {
    const s = spring(t - 0.2);
    return group({ y: (1 - s) * 80, opacity: s, effects: [shadow({ y: 20, blur: 40, color: "#000a" })] }, [
      rect({ x: 660, y: 390, width: 600, height: 300, radius: 32, fill: "#1e293b" }),
      text("Hello", { x: 960, y: 480, size: 96, weight: 800, align: "center", color: "#f8fafc" }),
    ]);
  },
});
```

| | |
|---|---|
| 图形 | `rect`、`circle`、`path`（SVG 路径数据）、`text` |
| 结构 | `group`，可设 `x`、`y`、`rotate`、`scale`、`opacity`、`effects`、`blend`（CSS 的混合模式）、`isolate` 和 `mask` |
| 特效 | `blur`、`shadow`、`glow` |
| 填充 | 纯色；`linear`、`radial` 和 `sweep` 渐变，可重复也可不重复 |
| 动效 | `progress`、`interpolate`、`spring`、`ease.*`、`mix`、`clamp`、`random(seed)` |
| 成片调色 | 合成上的 `contrast`、`saturation`、`vignette`、`grain` |

[`examples/hello.ts`](../examples/hello.ts) 是一个更长的例子，[`examples/hello.tsx`](../examples/hello.tsx)
是同样思路的 React 写法。

## 环境变量

| | |
|---|---|
| `NGM_CACHE` | 下载的字体、图片和视频存放的位置（默认 `~/Library/Caches/ngm`） |
| `NGM_FFMPEG` | 解码 WebM、MKV、Ogg、Opus 和 FLAC 用的 ffmpeg（默认先找 PATH，再找 Homebrew 的） |
| `NGM_FFPROBE` | 使用的 ffprobe（默认先找 `NGM_FFMPEG` 旁边的，再找 PATH） |
