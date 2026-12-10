# 支持范围

[English](support.md) · **简体中文**

这里详细列出 ngm 能画什么，以及哪些情况会让渲染停下。怎么使用 ngm 见[指南](guide.zh-CN.md)。

每一类都有对应的测试：[`bench/`](../bench) 里的一个合成，把各种情况都画一遍，分别用 ngm 和 Chromium（经 Remotion 渲染）渲染，再逐像素比较（`python3 bench/compare.py <Composition>`），用来查错位、缺东西、颜色不对；ngm 不追求和 Chromium 逐像素一致。每个测试当前的差异见 [DEVELOPING.md 里的表](DEVELOPING.md#checking-against-chromium)（这张数字表只在英文版里维护）。

- [样式和层叠](#样式和层叠)
- [布局](#布局)
- [盒子](#盒子)
- [文字](#文字)
- [特效](#特效)
- [列表和生成内容](#列表和生成内容)
- [图片](#图片)
- [内联 SVG](#内联-svg)
- [画布](#画布)
- [视频和声音](#视频和声音)
- [代码里的页面](#代码里的页面)
- [哪些情况会停下渲染](#哪些情况会停下渲染)
- [测试](#测试)

## 样式和层叠

- 样式表来源：CSS 文件、CSS modules、`<style>` 元素、`<link rel="stylesheet">`（写在组件里，或由代码加到 `document.head`）、代码写进样式表的规则（`insertRule`，styled-components 和 emotion 就是这么写的）、Tailwind 3 和 4、内联样式。用 `<link>` 或 `@import` 引入的样式表取不到时，渲染会停下并报错。
- 选择器：`:is`、`:where`、`:not`、`:has`、`:nth-child`、属性选择器、组合符；优先级、`@layer`、`!important`、嵌套、`@media`（按视频尺寸判断）、`@supports`、`@import`、`@property`。
- 颜色：颜色名、十六进制、`rgb()`、`hsl()`、`oklch()`、`color-mix()` 等；`calc()`、`min()`、`max()`、`clamp()`；自定义属性和 `var()`。
- 长度单位：`px`、`em`、`rem`、`%`、视口单位（`vw`、`vh`、`vmin`、`vmax`，以及带 `s`、`l`、`d` 前缀的写法）、`pt`、`pc`、`in`、`cm`、`mm`、`Q`，还有跟字体走的 `ch` 和 `ex`，数值和 Chromium 量出来的一致。其余单位（`lh`、`cap`、`ic`、`cqw` 等）会让渲染停下。
- Chromium 会丢弃的 CSS（拼错的值、不认识的函数），ngm 也同样丢弃；Chromium 接受哪些值，是拿 Chromium 本身核对过的。
- CSS 动画（`@keyframes`、`animation`），按视频的时钟走：元素所在 `<Sequence>` 开始以来的秒数。支持缓动函数（`steps()`、`linear()`，也可以写在每个关键帧里）、延迟、次数、方向、填充模式和 `paused`；数值按 CSS 的规则插值（长度、颜色、transform、滤镜、阴影、`clip-path` 等），`<svg>` 里和 `::before`、`::after` 上也一样。`animation-timeline`、`replace` 以外的 `animation-composition` 会让渲染停下，`<html>`、`<body>` 上的动画和当图片用的 SVG 文件里的动画也会。

## 布局

- 块、flexbox 和 grid（[Taffy](https://github.com/DioxusLabs/taffy)）；按名称放置的网格（`grid-template-areas`、命名网格线、`grid` 和 `grid-template` 简写）；`order`。
- `position` 的 relative、absolute 和 fixed，都和浏览器一样放在各自的包含块里；`z-index` 和层叠上下文，按浏览器的顺序绘制。
- 外边距、内边距、边框、`box-sizing`；按内容定尺寸（`min-content`、`max-content`、`fit-content`、`stretch`，`min-width` 和 `max-width` 里也行），`min-` 和 `max-` 尺寸，`aspect-ratio`；这些都可以用 `min()`、`max()`、`clamp()` 和 `calc()`；`display: none` 和 `contents`。
- 嵌在文字行里的 `inline-block`、`inline-flex` 和图片，支持 `vertical-align`。
- 浮动（`float: left` 和 `right`，Tailwind 的 `float-left`），文字逐行绕开浮动，后面的段落也一样；`clear`；首字下沉（浮动的 `::first-letter`）；包住浮动的盒子（`display: flow-root`、`overflow: hidden`、flex 和 grid 的项目）。
- 表格，用 `<table>` 或 `display: table` 等写的都行：列宽按 Chromium 的算法分（`table-layout: auto` 和 `fixed`、`colspan`、`rowspan`、`<col>` 的宽度），`border-spacing`，`border-collapse`（实线边框，相邻边框谁胜出和 Chromium 一致），单元格里的 `vertical-align`，行和行组的背景，`<thead>` 排最前、`<tfoot>` 排最后；文字行里的 `inline-table`。KaTeX 的公式也是用表格排版的，可以渲染。
- 多栏（`columns`、`column-count`、`column-width`、`column-gap`）：内容在行与盒子之间断开，按 Chromium 的方式平衡各栏（`orphans`、`widows`、`break-inside: avoid`），或者按高度依次填满（`column-fill: auto`）；各种样式的 `column-rule`；跨栏断开的盒子按切片画。
- 相对定位的行内元素（`<span style={{ position: "relative", top: -4 }}>`），在它所在的行里移动。
- 文字行里绝对定位的盒子（角标、词下面的横条、词后面的高亮）：放在它在行里本来的位置，或者按包着它的相对定位行内元素来定位；那个行内元素设了 z-index 时会形成层叠上下文。
- 合成的子元素和 Remotion 一样，是一列 flex 项目，容器和视频一样大。
- 代码可以读出元素在哪，数值和 Chromium 一致：`getBoundingClientRect()` 和 `getClientRects()`（算上变换；行内元素给出每一行的框）、`offsetLeft`、`offsetTop`、`offsetWidth`、`offsetHeight`、`offsetParent`、`clientWidth`、`clientHeight`、`scrollWidth`、`scrollHeight`；`ResizeObserver`，在这一帧画出来之前通知。SVG 图形的 `getTotalLength()`、`getPointAtLength()` 和 `getBBox()`。

## 盒子

- 背景：颜色、渐变（linear、radial 和 conic，重复或不重复，支持过渡提示点）和图片，可设尺寸、位置和平铺（`background-size`、`-position`、`-repeat`）。
- 各种样式的边框（solid、dashed、dotted、double、groove、ridge、inset、outset，明暗和 Chromium 一致），每条边可分别设颜色和样式；`border-radius`（包括椭圆角）。
- `box-shadow`（包括 inset）；`outline`（各种样式）和 `outline-offset`；`overflow: hidden`。
- 在 Chromium 对齐整像素的地方，边缘同样对齐到整像素。

## 文字

- 一个段落里带内联元素（`<b>`、`<span style>`…）的文字，内联元素带背景、边框或内边距也可以。
- 字体族、字号、字重、样式；`line-height`、`letter-spacing`、`word-spacing`、`text-align`、`text-indent`、`text-transform`、`white-space`。每行的位置和 Chromium 一致，精确到 1/64 像素。
- 断行位置和 Chromium 一致（URL 的 `/` 后面不断），支持 `word-break`、`overflow-wrap`、`line-break` 和 `text-wrap: balance` 或 `pretty`（行长的均衡方式和 Chromium 相同）。
- 断词连字符：在软连字符（`&shy;`，U+00AD）处断开的行末尾会画出连字符；`hyphens: auto` 按元素的语言（`lang`，没写就当英语）在 macOS 上 Chromium 断词的位置断开单词，支持 `hyphenate-limit-chars`。
- `text-decoration`：下划线、上划线和删除线；solid、double、dotted、dashed 和 wavy；颜色、粗细和 `text-underline-offset`；遇到下伸部分会断开。
- `text-shadow`、`-webkit-text-stroke`（支持 `paint-order`）、`text-overflow: ellipsis`、`-webkit-line-clamp`、`background-clip: text`。
- OpenType 特性：`font-variant-numeric`（`tabular-nums`…）、`font-variant-ligatures`、`font-kerning`、`font-feature-settings`；`font-stretch`；可变字体的轴（`font-variation-settings`）。
- 字体回退和 macOS 上的 Chromium 一致；字体没有粗体或斜体时，按 Chromium 的方式生成伪粗体、伪斜体。
- 字形按 macOS 上 Chromium 的 Skia 的方式栅格化，所以文字的粗细和边缘都一样。
- 中文和日文：
  - 竖排（`writing-mode: vertical-rl`、`sideways-rl`、`sideways-lr`，以及单行的 `vertical-lr`），字符直立时使用字体的竖排字形和度量（`text-orientation: mixed` 或 `upright`）；
  - 全角标点按 Chromium 的方式做标点挤压（`text-spacing-trim: normal` 或 `space-all`）。

## 特效

- `opacity`；`transform`、`translate`、`rotate` 和 `scale`，支持 `transform-origin`。
- 3D：变换和 Chromium 一样压平到页面上，或者以透视呈现（父元素的 `perspective` 和 `perspective-origin`，或 `perspective()`）；用 `transform-style: preserve-3d` 共享同一个 3D 空间的盒子，从后往前画；`backface-visibility`。
- `filter`：`blur`、`drop-shadow`、`brightness`、`contrast`、`saturate`、`grayscale`、`sepia`、`invert`、`hue-rotate`、`opacity`；用 `url(#id)` 引用的 SVG 滤镜（ngm 能画的那些，见下文），包括两个方向模糊量不同的模糊（`stdDeviation="0 8"`，运动模糊），可以单独用，也可以和滤镜函数写在一个列表里（`url(#a) blur(2px)`）。
- `backdrop-filter`，支持滤镜函数（毛玻璃效果，Tailwind 的 `backdrop-blur`）：盒子后面的内容，边缘按镜像处理，跟着盒子旋转、缩放，画在它的背景下面，也受它的透明度影响。
- `mix-blend-mode`（所有混合模式）和 `isolation`；`background-blend-mode`，每层背景和它下面的背景层及背景色混合。
- `clip-path`，支持 `inset()`、`rect()`、`xywh()`、`circle()`、`ellipse()`、`polygon()`、`path()` 和盒子。
- 蒙版：用渐变或图片做 `mask-image`，`mask-size`、`-position`、`-repeat`、`-origin`、`-clip`、`-composite` 和 `-mode`，`mask` 简写，以及 `-webkit-` 前缀的写法。
- 任意色彩空间里的渐变（`in oklab`），抖动方式和 Chromium 一致。

## 列表和生成内容

- 带 `content` 的 `::before` 和 `::after`（字符串、`attr()`、引号，`<q>` 的引号也算，按元素的 `lang` 取对应语言的引号：`zh-Hant` 和 `ja` 是「」，`fr` 是 «»，`de` 是 „“……），和普通元素一样排版：行内、块、flex 或 grid 项目、定位的覆盖层。
- 计数器：`counter-reset`、`counter-increment` 和 `counter-set`，在 `::before`、`::after` 和 `::marker` 里用 `counter()` 和 `counters()`（2.1.3 这样的多级编号）读出，计数样式和列表标记支持的一样；list-item 计数器也能读。
- `::first-letter`：块的首字连同前后的标点，不管它在哪里（span 里、块里第一个段落里、`::before` 加的内容里），Chromium 在首字上认的属性都支持：字体、颜色、背景、边框、内外边距、装饰线、阴影、`float`（首字下沉，首字直接在块里时）。
- 列表标记的位置和大小和 Chromium 画的一致：实心圆、空心圆和方块，CSS 预定义计数样式里的数字（十进制、罗马数字、字母、希腊字母；中日韩数字，比如 `simp-chinese-informal` 的“十一、”和 `cjk-decimal`；假名；阿拉伯、波斯、天城文、泰文等文字的数字；希伯来、亚美尼亚、格鲁吉亚、埃塞俄比亚数字），带各自的后缀，以及字符串，放在列表项外面或里面；编号按列表的 `start`、`reversed` 和列表项的 `value` 计算，样式由 `::marker` 决定（Tailwind 的 `marker:`）。

## 图片

- `<img>`，支持 `object-fit`、`object-position` 和 `image-rendering: pixelated`（或 `crisp-edges`）。
- PNG、JPEG、WebP、GIF、AVIF；放大用双线性插值，缩小时先按能减半的次数逐级减半再取样，和 Chromium 一样。
- SVG 文件按矢量绘制，可以放在 `<img>` 里，也可以做背景图或蒙版图，尺寸和适配方式和 Chromium 一致。

## 内联 SVG

- 形状、路径、分组、嵌套视口、变换；描边的端点、连接、斜接和虚线（包括 `pathLength`，用来做线条逐渐画出的效果），`vector-effect="non-scaling-stroke"`；`paint-order`；SVG 里元素上的 `mix-blend-mode` 和 `isolation`。
- 线性和径向渐变（支持焦点）、`<pattern>` 图案填充、裁剪路径（`<clipPath>`，或 `inset()` 这类 CSS 形状，按元素的描边框、填充框或视口算）、蒙版、`<use>`、`<symbol>` 和 `<image>`；`url(#id)` 和 `<use>` 指向的元素可以在页面上另一个 `<svg>` 里（包括隐藏的、专放定义的那种），和 Chromium 一样。
- 路径、直线、折线和多边形上的标记（marker：箭头、顶点上的圆点）：随路径转向（`orient="auto"`、`auto-start-reverse`、固定角度），按描边宽度缩放或用用户单位，裁到自身框内或不裁，`context-fill` 和 `context-stroke`（`<use>` 画出的内容里也行），`paint-order: markers`。
- 带 `<tspan>` 的文字（`<tspan>` 可以用 `x`、`y`、`dx`、`dy` 单独定位：分行、上标）、`text-anchor` 和 `dominant-baseline`，字体特性（`tabular-nums` 等）和可变字体设置同样生效；`xml:space="preserve"`。
- 滤镜：模糊（两个方向可以各用各的模糊量）、发光和阴影（`feDropShadow`、用基本滤镜拼出的同样效果、Figma 导出的写法，一张图下面叠几层也行），内阴影（Figma 导出的写法），颜色矩阵（包括“粘滞”效果用的阈值矩阵），`feComponentTransfer`（色调分离、双色调、“粘滞”效果，以及 lottie-web 反向遮罩用的 alpha 反转），`feMorphology`（加粗、变细；描边、带扩展的发光），CSS 的滤镜函数；`feTurbulence` 的噪声（胶片颗粒、纸张质感），可以直接用，也可以再过颜色矩阵、填色、合并和 `feBlend` 的各种模式；还能用 `feDiffuseLighting`、`feSpecularLighting`（平行光、点光源、聚光灯）给噪声打光，做出揉皱的纸、石头、浮雕；`feDisplacementMap` 可以用噪声或填色做置换贴图（水波、热浪、撕纸边、故障条纹，以及垫在画面下面的贴纸撕边）。
- 样式表规则和 Tailwind 类对 SVG 里的元素同样生效；CSS 变换以 `transform-origin` 为原点。

## 画布

`<canvas>` 及其 2D 上下文：

- 路径（圆弧、曲线、`roundRect`、`Path2D`，也支持 SVG 路径数据），填充和描边（端点、连接、斜接、虚线），变换。
- 线性、径向和锥形渐变，裁剪，`globalAlpha` 和各种合成操作。
- 图案（`createPattern`，图片或画布都行，各种重复方式，`setTransform`）和阴影（`shadowBlur`、`shadowColor`、`shadowOffsetX`/`Y`），用于填充、描边、文字和图片。
- 文字：`fillText` 和 `strokeText`（支持 `textAlign`、`textBaseline`、`maxWidth`、`letterSpacing`；纯色、渐变或图案都行；描边按 `lineWidth`、`lineJoin`、`miterLimit`）和 `measureText`，返回的数字和 Chromium 一致，精确到字体单位。
- 图片：`drawImage` 画 `new Image()`、`<img>`、另一个画布或 `OffscreenCanvas`，整张或局部，支持 `imageSmoothingEnabled` 和 `imageSmoothingQuality`，取样和缩小方式和 Chromium 一致。
- 视频帧（`<OffthreadVideo>` 和 `<Video>` 的 `onVideoFrame`，颜色分别和 Chromium 对这两者的处理一致）。
- `filter`，支持所有 CSS 滤镜函数。
- 像素：`ImageData`、`createImageData` 和 `putImageData`（也可以只放其中一块；和浏览器一样，放上去的像素直接替换原来的内容，不受变换、裁剪和 `globalAlpha` 影响），以及读回：`getImageData` 和 `toDataURL`（PNG 或 JPEG）会把画布画出来再读回，所以从文字或图片取样生成粒子、逐像素写的滤镜、把画布当 `<img>` 显示都能用。

设为 `src` 的图片会立刻读取（读不到就渲染会停下并报错），它的 `load` 事件在下一轮触发，`<img>` 的 `onLoad` 也一样。

## 视频和声音

见[指南](guide.zh-CN.md#视频和声音)：`<Video>`、`<OffthreadVideo>` 和 `<Audio>`，颜色和混音都和 Remotion 一致。

ngm 能写出的格式（见[输出](guide.zh-CN.md#输出)）：MP4 里的 H.264 或 HEVC，`.mov` 里的 ProRes 或 HEVC，GIF，PNG 帧和静帧；声音都是 AAC。加 `--transparent` 时：ProRes 4444、带 alpha 的 HEVC、GIF、PNG。VP8 或 VP9（WebM）、AV1 和单独的音频还不能写：路径或 `--codec` 要求这些时会报错。

## 代码里的页面

代码看到的页面和浏览器里一样，库常用的这些都有：

- 通过 ref 拿到的元素，属性和内联样式是活的；节点树（`children`、`childNodes`、`parentNode`、兄弟节点）、`querySelector()` 和 `querySelectorAll()`、`matches()`、`closest()`、`getElementById()`；创建、移动元素、文本和片段。
- 以字符串给出的 HTML（`dangerouslySetInnerHTML`、`innerHTML`），按 Chromium 的规则解析：KaTeX、shiki、代码高亮库、markdown 生成的就是这种。里面的脚本不会执行。
- `getComputedStyle()`：`width`、`height`、内边距和边框按布局结果给；关键字、数字、颜色（`rgb()` 形式）、长度（换算成 px）和自定义属性按层叠结果给。
- `window` 是一个和视频一样大的页面：`innerWidth`、`innerHeight`、`devicePixelRatio`（1）、`matchMedia()`（浅色模式，没有减少动效）、`navigator`。事件监听照收，但永远不会触发：页面不会缩放、滚动或被点击。
- Portal（`createPortal`）渲染到给定的元素里。代码加到 `document.body` 里的元素排在合成后面，和页面上一样：放在画面里就画出来；为量文字放到画面外很远的元素看不见。
- 给读屏软件准备的隐藏文字（绝对定位盒子上的 `clip: rect(0 0 0 0)` 或 `clip-path: inset(50%)`，KaTeX 的 MathML）不画。
- `XMLHttpRequest`，请求和 `fetch()` 走同一条路；SVG `<image>` 的 `load` 事件，和 `<img>` 一样；带命名空间的属性（`setAttributeNS`）；SVG 文字的 `getComputedTextLength()`，`<defs>` 里的也能量。Lottie 动画可以用 lottie-web 播放，SVG 和 canvas 渲染器都行（见[使用指南](guide.zh-CN.md#lottie)）。
- ngm 因为做不到而抛出的错误，就算被代码自己 catch 住（lottie-web 会吞掉每一帧里抛出的错误），也照样让这一帧停下报错。

## 哪些情况会停下渲染

遇到下面这些，渲染会停下并报错，说明是什么、在哪里。大多数已在计划中，属于 Remotion 的部分（见“代码”）除外：ngm 保留 Remotion 的核心 API，不再往下跟。不会用错误的画法代替。

**布局和 CSS**

- `subgrid`、`masonry`；MathML。
- 多栏里的：`column-span: all`，强制分栏（`break-before: column`），`column-height`，`column-wrap: wrap`；栏里再套多栏，inline-block、竖排或从右到左的多栏；比一栏还高的 flex 盒子、grid 或表格（ngm 不拆分它们）。
- 跟在同一行文字后面的浮动，或者行内元素里面的浮动（把它放到块的最前面）；竖排文字里的浮动；`shape-outside`。
- 表格里的：标题（caption），列和列组的背景，实线以外的合并边框（dashed、double……），行和单元格的百分比高度，`empty-cells: hide`；表格以外的表格部件（`display: table-row` 等）。
- 行内元素上的：`box-shadow`、`backdrop-filter`，百分比的相对偏移。
- 在透视里（或者在透视里的盒子里面）的盒子上的 `backdrop-filter`，以及用 SVG 滤镜（`url()`）的 `backdrop-filter`。
- 不是 `auto` 的 `hyphenate-character`；`min-height` 和 `max-height` 里的 `min-content` 等关键字。
- `content` 里的图片，`::first-line`，`initial-letter`；页面自己定义的计数样式（`@counter-style`），图片或展开三角形式的列表标记；对 list-item 计数器用 `counter-reset` 等（给列表项重新编号）。
- `preserve-3d` 里互相穿插的盒子；透视中跑到观察者身后的盒子。
- 更多竖排情形：竖排文字里的盒子、flex 或 grid，多行 `vertical-lr`，`text-combine-upright`。
- `text-spacing-trim: space-first` 和 `trim-start`。
- ngm 画不了的背景图或蒙版图（`image-set()`、`cross-fade()`），`<svg>` 之外的 `clip-path: url(#…)`。
- 两个方向模糊量不同的模糊，用在旋转了非 90 度整数倍的盒子上，或用作阴影的模糊；横竖缩放比例不同的盒子上的阴影或发光。
- 超过 168 个色标的渐变。
- Chromium 用系统外观绘制的元素：表单控件，以及自身没有背景或边框的 `<button>`。

**SVG**

- `<textPath>`、逐个字符定位（`x="1 2 3"`、`rotate`）、`textLength`、`<foreignObject>`、用渐变画的不缩放描边、用 `<pattern>` 图案描边或填充文字、取自渐变或图案的 `context-fill`、`context-stroke`、SVG 自带的动画（`<animate>`）。
- ngm 不画的基本滤镜（用元素自己的画面做置换贴图，在模糊或阴影之后让透明处变得可见的 `feFuncA`，给元素自己的画面打光或用 `feBlend` 的模式混合，比如斜面浮雕），或组合方式不同的滤镜（由另一个阴影投出的阴影、内阴影以外的 `arithmetic`，`feTurbulence` 的噪声再做模糊或和元素自己的画面合在一起）。

**画布**

- 带虚线（`setLineDash`）的 `strokeText`；字号或字重相对画布元素来定的字体（`2em`、`larger`、`bolder`），small-caps，从右到左的文字。
- SVG 滤镜（`url()`），在画布上画 SVG 图片或 ImageBitmap，`isPointInPath`。
- 在 `clip()` 里用 `source-in`、`source-out`、`destination-atop`（lottie-web 的 canvas 渲染器画某些遮罩时会用到，改用它的 SVG 渲染器）。
- WebGL。

**代码**

- 在页面里量 `<svg>` 里面的元素（对 `<rect>` 调 `getBoundingClientRect()`）、编组或文字的 `getBBox`、`<tspan>` 的 `getComputedTextLength`、里面没有文字的行内元素；尺寸写成百分比或 `em` 的 SVG 图形的长度和包围盒；`element.animate()`；滚动元素。
- 用 `getComputedStyle()` 读 ngm 还算不出的值（变换、阴影、百分比），或读 `<svg>` 里元素的样式；`querySelector()` 里的 `:has()`。
- 不打算做：除 `@remotion/transitions`、`@remotion/google-fonts` 和 `@remotion/fonts` 以外的 `@remotion/*`
  包；转场里 fade、slide、wipe、flip、clock-wipe、iris、none 以外的效果（可以写成自定义
  presentation），以及 `motionBlur`。
- 代码加到 `document.head` 里的元素，样式表（`<style>`、`<link>`）除外；加到页面里的 `<script>`（不会执行）。
- 不打算做：`Easing.spring({ allowTail: true })`、`Interactive.withSchema()`（Remotion 已弃用，改用
  `Interactive.create()`）。

## 测试

| 范围 | 测试 |
|---|---|
| CSS 特性，每项一格 | [`Features.tsx`](../bench/remotion/src/Features.tsx) |
| Tailwind 4 和 3、lucide-react、clsx、tailwind-merge | [`bench/tailwind`](../bench/tailwind), [`bench/tailwind3`](../bench/tailwind3) |
| 转场、时间属性、`Interactive`、在 CSS 值之间做 `interpolate()` | [`Scenes.tsx`](../bench/remotion/src/Scenes.tsx) |
| Web 字体、Google Fonts、`@remotion/fonts` | [`bench/fonts`](../bench/fonts) |
| 字体族、回退、伪粗体和伪斜体 | [`Families.tsx`](../bench/data/src/Families.tsx), [`Fallback.tsx`](../bench/remotion/src/Fallback.tsx) |
| 文字：字重、字号、间距 | [`Typography.tsx`](../bench/remotion/src/Typography.tsx) |
| 断行、行高、断词连字符 | [`Breaks.tsx`](../bench/remotion/src/Breaks.tsx), [`Leading.tsx`](../bench/remotion/src/Leading.tsx), [`Hyphens.tsx`](../bench/remotion/src/Hyphens.tsx) |
| 文字装饰线 | [`Decorations.tsx`](../bench/remotion/src/Decorations.tsx) |
| 竖排、中日韩标点 | [`Vertical.tsx`](../bench/remotion/src/Vertical.tsx), [`Punctuation.tsx`](../bench/remotion/src/Punctuation.tsx) |
| 混合模式、蒙版、渐变 | [`Compositing.tsx`](../bench/remotion/src/Compositing.tsx)、[`Layers.tsx`](../bench/remotion/src/Layers.tsx) |
| 背景滤镜 | [`Glass.tsx`](../bench/remotion/src/Glass.tsx) |
| 浮动 | [`Floats.tsx`](../bench/remotion/src/Floats.tsx) |
| 包含块、z-index；文字行里定位的盒子 | [`Positioning.tsx`](../bench/remotion/src/Positioning.tsx)、[`Badges.tsx`](../bench/remotion/src/Badges.tsx) |
| `clip-path` | [`Clipping.tsx`](../bench/remotion/src/Clipping.tsx) |
| 变换、透视、`preserve-3d` | [`Transforms.tsx`](../bench/remotion/src/Transforms.tsx), [`Perspective.tsx`](../bench/remotion/src/Perspective.tsx) |
| 边框和轮廓 | [`Borders.tsx`](../bench/remotion/src/Borders.tsx) |
| 按名称放置的网格、`order` | [`Grids.tsx`](../bench/remotion/src/Grids.tsx) |
| 表格 | [`Tables.tsx`](../bench/remotion/src/Tables.tsx) |
| 多栏 | [`Columns.tsx`](../bench/remotion/src/Columns.tsx) |
| 按内容定的宽度、`min()`、`max()`、`clamp()` | [`Limits.tsx`](../bench/remotion/src/Limits.tsx) |
| `::before`、`::after`、`::first-letter`、列表标记 | [`Generated.tsx`](../bench/remotion/src/Generated.tsx), [`Lists.tsx`](../bench/remotion/src/Lists.tsx)、[`Counters.tsx`](../bench/remotion/src/Counters.tsx)、[`Numbering.tsx`](../bench/remotion/src/Numbering.tsx)、[`FirstLetter.tsx`](../bench/remotion/src/FirstLetter.tsx) |
| 合成自身的布局 | [`Stage.tsx`](../bench/remotion/src/Stage.tsx) |
| 图片、SVG 文件做背景 | [`Pictures.tsx`](../bench/remotion/src/Pictures.tsx), [`Patterns.tsx`](../bench/remotion/src/Patterns.tsx) |
| 内联 SVG、图案、噪声、页面元素上的 SVG 滤镜 | [`Vectors.tsx`](../bench/remotion/src/Vectors.tsx)、[`Tiles.tsx`](../bench/remotion/src/Tiles.tsx)、[`Grain.tsx`](../bench/remotion/src/Grain.tsx)、[`Filtered.tsx`](../bench/remotion/src/Filtered.tsx)、[`Transfers.tsx`](../bench/remotion/src/Transfers.tsx)、[`Morphology.tsx`](../bench/remotion/src/Morphology.tsx)、[`Tspans.tsx`](../bench/remotion/src/Tspans.tsx)、[`Chains.tsx`](../bench/remotion/src/Chains.tsx)、[`Stacked.tsx`](../bench/remotion/src/Stacked.tsx)、[`Inner.tsx`](../bench/remotion/src/Inner.tsx)、[`Markers.tsx`](../bench/remotion/src/Markers.tsx)、[`Lighting.tsx`](../bench/remotion/src/Lighting.tsx)、[`Displaced.tsx`](../bench/remotion/src/Displaced.tsx) |
| 画布 | [`Canvas.tsx`](../bench/remotion/src/Canvas.tsx), [`CanvasText.tsx`](../bench/remotion/src/CanvasText.tsx), [`CanvasImages.tsx`](../bench/remotion/src/CanvasImages.tsx), [`CanvasFilters.tsx`](../bench/remotion/src/CanvasFilters.tsx), [`CanvasShadows.tsx`](../bench/remotion/src/CanvasShadows.tsx), [`CanvasPatterns.tsx`](../bench/remotion/src/CanvasPatterns.tsx)、[`CanvasStroke.tsx`](../bench/remotion/src/CanvasStroke.tsx)、[`CanvasPixels.tsx`](../bench/remotion/src/CanvasPixels.tsx) |
| 视频、声音、画在画布上的视频帧 | [`bench/media`](../bench/media)（素材由 `./make-assets.sh` 生成） |
| 数据、`fetch`、`calculateMetadata`、图表 | [`bench/data`](../bench/data) |
| Lottie（lottie-web：蒙版、遮罩、图片、文字） | [`Lottie.tsx`](../bench/remotion/src/Lottie.tsx) |
| 测速用的场景 | [`Cards.tsx`](../bench/remotion/src/Cards.tsx), [`Dense.tsx`](../bench/remotion/src/Dense.tsx) |
