# 开发说明

[English](DEVELOPING.md) · **简体中文**

这一页讲原则、代码结构、构建和对照检查，写给要改 ngm 的人；怎么用 ngm 见 [README](../README.zh-CN.md)。

有两部分只在英文版里维护，因为几乎每次提交都会改到它们：

- 每个对照合成和 Chromium 的差异数字：[Checking against Chromium](DEVELOPING.md#checking-against-chromium)
- 实测 Chromium 行为得出的规则，也就是“踩过的坑”：[Things learned the hard way](DEVELOPING.md#things-learned-the-hard-way)（本页末尾有一份中文索引）

## 原则

- **视频像网页一样写**：React 组件，用 CSS 排版上色，用 SVG 和 canvas 作图，每一帧是帧号的函数。渲出来是作者想要的样子：排版、文字、颜色、动画都和 Chromium 画的一样。这就是标准。和 Chromium 逐像素一致不是目标（2026 年 12 月 9 日起）；`bench/compare.py` 用来发现看得出来的错误（盒子错位、文字缺失、颜色不对），不是去追最后一个色阶。
- **用 Remotion 的核心 API，不跟 Remotion**（2026 年 12 月 10 日起）。帧接口（`useCurrentFrame`、`interpolate`、`spring`、`<Sequence>`、`<Composition>`……）就是 Remotion 文档里的那套：人和 AI 本来就会写，所以给 Remotion 写的视频只要不超出这些就能渲。ngm 已有的 Remotion 部分保留，但不再往下跟：不再补 `@remotion/*` 包，不再加它的 API，也不再为对齐它的行为去实测。新加的东西按 ngm 自己的设计，从 `ngm` 导出。下一步做什么，看写 React 和 CSS 的人会不会用到，不看 Remotion 项目导入了什么。
- **好用优先**：清楚的报错、快的预览和快的渲染。
- **功夫下在速度上。** 照 Chromium 的画法画费时间的地方，就用快的画法。`--exact`（`Meta::exact`）为它已经覆盖的部分（颜色滤镜用 8 位图层、渐变加抖动）保留 Chromium 的画法；不再往里加新东西，碍事时可以拿掉。
- **不运行任何 Remotion 许可的代码。** `remotion`、`remotion/*` 和 `@remotion/*` 只会解析到 ngm 自己照 Remotion 公开文档写的实现。没写的就报错，哪怕原包已经装了。没有开关可以改跑原版。
- **绝不悄悄替换。** 拿不到的字体（下载失败、文件缺失）、一直没有 continue 的 `delayRender()`、抛异常的组件：每一种都会让渲染停下并报错，说明是什么、在哪里。错的视频比没有视频更糟。
- **界线在哪：页面在 Chromium 里画出来的东西，这一帧会不会缺掉或画错？** 只有会，ngm 才停下。所以：
  1. Chromium 丢弃的 CSS（拼错的值、它不认识的属性、它解析不了的选择器），ngm 同样丢弃：这条声明作废，层叠回落到它之前的值。绝不报错：Chromium 照常画出来的，ngm 也必须能渲染。ngm 靠对照 Chromium 核对过的规则（`CSS.supports`、`dom/css-data.mjs`）区分写错和没实现；分不清的算没实现。
  2. 不改变画面的 CSS 放行：`cursor`、`user-select`、`transition`（它只在两帧之间样式变化时起作用，而 Remotion 的文档说明它在渲染中本来就不可用）。
  3. 会改变画面、而 ngm 画不了的 CSS，渲染会停下并报错，指出属性、值和元素。用系统外观绘制的元素（没加样式的 `<button>`、表单控件）也一样。
- 目前只支持 Apple 芯片的 macOS。

## 代码结构

```
crates/ngm/src/
  main.rs            命令行：render、still、preview
  script/            JavaScript 这一侧
    mod.rs           Script（用 oxc 编译 TS/JSX，保留 source map，把报错
                     映射回源码）、Instance（一个 QuickJS 运行时：PRELUDE、
                     web.js、运行时、入口）、等待 promise/计时器/delayRender
                     的 settle 循环、原生函数（__ngm_*）
    web.js           计时器（虚拟时间）、TextEncoder/Decoder、atob/btoa、
                     fetch/Headers/Response、console；用 include_str! 嵌入
    intl.js          Intl（NumberFormat、DateTimeFormat、PluralRules）和
                     toLocaleString，数据来自 intl.data 的各地区表
    intl-data.mjs    从 Remotion 的 Chromium 生成 intl.data，并拿它核对
                     intl.js（node intl-data.mjs）
    runtime.js       由 runtime/ 构建而来（已提交；不要手改）
    npm.rs           包解析（exports、browser、module、main）、
                     CommonJS 识别、路径规范化
    styles.rs        CSS 导入、远程样式表
    tailwind.rs      运行项目自带的 tailwindcss
  dom/               浏览器那部分
    mod.rs           把序列化后的 React 树降为盒子；<video>、媒体提示
    sheet.rs select.rs  样式表、选择器、层叠
    animate.rs       按视频时钟跑的 CSS 动画：时间、缓动、数值插值
    html.rs          以字符串给出的 HTML（dangerouslySetInnerHTML）解析成
                     元素（html5ever），在读页面之前
    generated.rs     作为元素的 ::before 和 ::after、content、引号
    list.rs          列表标记：计数器样式、项目符号的几何
    table.rs         表格：整理行和单元格，按 Chromium 的方式分列宽，
                     合并边框，单元格的 vertical-align
    columns.rs       多栏：内容先排成一栏，在 Blink 会断开的地方切开，
                     按它的方式平衡各栏
    style.rs         计算样式；UA 默认值；font-family 映射；
                     简写和别名到实际读取的长属性
    support.rs       Chromium 认识的每个 CSS 属性：读取、无影响、或
                     未实现（除非设成无害的值，否则报错）；
                     以及这些属性里 Chromium 会丢弃哪些值
    css-data.mjs     生成 css.data：Chromium 对一批值的 CSS.supports()
                     结果，support.rs 的测试拿它核对
    css.rs           值：长度、颜色、渐变、calc()
    paint.rs         Taffy 排版 -> 显示列表；行内盒子
    svg.rs           内联 <svg>
  text.rs            parley 排版；Web 字体注册和按需加载；
                     Chromium 在 macOS 上的字体度量特例
  hyphen.rs          单词在哪断开（`hyphens: auto`）：CoreFoundation 的
                     断词，Blink 的长度限制
  fonts.rs google.rs fetch.rs   @font-face、Google Fonts、下载（curl）
  media.rs           音视频解码：AVFoundation（objc2）、ffmpeg
  yuv.rs             把视频采样转成 RGB，和 Remotion 的进程转出来的一样
                     （swscale 的查找表）
  noise.rs           feTurbulence 的噪声（和 Chromium 的 GPU 算出来的一样），
                     以及颜色矩阵、合并在它上面得到的结果，编译给
                     render/made.wgsl 在 GPU 上生成
  pixels.rs          代码放到画布上的像素，留给渲染器用
  render/            Vello 绘制、特效层（compute）、滤镜自己生成的图
                     （made.rs）、输出（YUV）
  encode/            pipeline.rs（线程、分块、VT+x264 混合编码、
                     PNG 帧、GIF、预览）、vt.rs（H.264、HEVC、ProRes）、
                     x264.rs、
                     mp4.rs（MP4 和 QuickTime 封装）、audio.rs（混音）、
                     aac.rs（AudioToolbox）
  preview.rs .html   `ngm preview`：只用 std 的 HTTP 服务器和页面
runtime/src/         嵌入的 JS：host.js（React reconciler 的 host）、
                     element.js（代码看到的页面：属性和样式是活的元素、
                     节点树、选择器、排版后的位置、getComputedStyle、
                     head 和 body 里的东西、样式表的规则、window；
                     ResizeObserver）、
                     index.js（合成、帧）、video.js（Remotion API）、
                     fonts.js、draw.js、canvas.js（<canvas> 和它的 2D
                     上下文，保存为渲染器的节点）
vendor/taffy         带 calc() 的 Taffy 0.16（见 vendor/README.md）
vendor/parley*       parley 0.14：行位于小数像素位置、Blink 额外的 ascent
vendor/vello*        Vello 0.12：曲线展平更细、检查工作缓冲区、
                     字形照 Chromium 加粗和弯曲（vendor/README.md）
bench/               对照项目（每个都是 Remotion 项目）和工具
scripts/package.sh   发布时打包的内容（见下面的“发布”）
docs/                本文件；面向用户的文档，各有英文（x.md）和中文
                     （x.zh-CN.md）两版；images/ 放 README 的图
skills/ngm/          给 AI agent 装的 skill（npx skills add）：命令、怎么看帧、
                     会让渲染停下的写法该换成什么
```

### 一帧从头到尾

1. `Script::load` 编译入口文件（被 import 到时再编译更多文件）。
2. `Instance::new` 在 QuickJS 里执行运行时和入口；`meta()` 调用 `__ngm_meta`（calculateMetadata、lazyComponent）。
3. `frame(i)` 调用 `__ngm_frame`：React 渲染成普通对象，再序列化成 JSON。如果有未结束的 `delayRender()`，`settle()` 会运行 promise 任务和计时器，直到它结束。
4. `dom::lower`：层叠、Taffy 排版、文字、绘制 -> 显示列表。
5. `render::Painter` 用 Vello 把它画出来（特效是 compute pass）；`render/output.rs` 转成 YUV，交给 VideoToolbox 和/或 x264。
6. 最后一帧之后：`encode/audio.rs` 混合每帧列出的声音，`aac.rs` 编码，`mp4.rs` 写出两条轨。

## 构建

```sh
brew install x264            # 默认构建会静态链接它（GPL）
cargo build --release
cargo test --release -p ngm
```

改了 `runtime/src/` 里的任何文件，先重建 bundle，再跑 cargo：

```sh
(cd runtime && npm install && npm run build)   # 写出 crates/ngm/src/script/runtime.js
cargo build --release
```

`crates/ngm/src/script/web.js` 和 `src/preview.html` 由 cargo 直接嵌入，不需要 npm 这一步。

objc2 只在 debug 构建里检查 `msg_send!` 的类型编码。改了 `media.rs`（AVFoundation）之后，还要在 debug 下跑它的测试：`cargo test -p ngm --lib media`。

### 发布

发布就是打一个 tag，在它的发布页上放预编译的程序，Homebrew tap（kadaliao/homebrew-tap 的
`Formula/ngm.rb`）装的就是它。版本号是 Cargo.toml 里 workspace 的版本。

```sh
./scripts/package.sh    # 写出 dist/ngm-v<版本>-macos-arm64.tar.gz 和 x264 的源码包
git tag v<版本> && git push origin main v<版本>
gh release create v<版本> dist/ngm-v<版本>-macos-arm64.tar.gz dist/x264-*.tar.bz2
gh workflow run bump.yml -R kadaliao/homebrew-tap   # 不跑的话 tap 也会在 6 小时内跟上
```

`package.sh` 构建的程序支持 macOS 26 及更新的版本（Homebrew 的 x264 是为 26 编译的），不带调试信息，并把 panic 信息里路径中的 `$HOME` 去掉。程序链接了 x264，
所以按 GPL 发布：x264 的源码一起放在发布页上，压缩包里的 NOTICE.md 列出其中各部分的许可
（x264、React 和各个 crate）。

它用 Developer ID（`SIGN_IDENTITY`）给程序签名，开 hardened runtime、带时间戳，再提交公证，
这样用浏览器直接下载的程序 macOS 也会放行（Homebrew 下载的文件不带隔离标记，`brew install`
本来就不受影响）。公证用 App Store Connect API 密钥：`NOTARY_KEY`、`NOTARY_KEY_ID`、
`NOTARY_ISSUER`，没设置时从 `~/.appstoreconnect/notary.env` 读。签名要用登录钥匙串，SSH 会话里
用不了（codesign 报 `errSecInternalComponent`）：在这台 Mac 自己的终端里跑，或者写个 `.command`
用 `open -a Terminal` 打开。

## 和 Chromium 对照

标准是 Chromium 画出来的样子，Remotion 的渲染只是拿到 Chromium 画面的办法：它就是 headless Chromium 里页面的截图。所以 `bench/` 下每个带 `package.json` 的目录都是一个 Remotion 项目（先在里面 `npm install` 一次）。`compare.py` 用两边各渲染几帧，报告平均差（/255）和相差超过 16 的像素占比；图片写到 `out/compare/<id>/`（`pair-N.png`：上面是 Remotion）。

```sh
python3 bench/compare.py Features --frames 60
python3 bench/compare.py Showcase --project bench/tailwind --frames 60
```

合成名和 `--project` 要分成两个参数传（用引号括在一起，会建出一个以整串命名的目录）。

`python3 bench/all.py` 跑对照表的每一行，并标出变动的数字（`bench/all.py Canvas` 只跑名字以它开头的）。大约十分钟，改了任何和绘制有关的东西之后都要跑。

当前数字在英文版的[对照表](DEVELOPING.md#checking-against-chromium)里。哪个数字变大了，在解释清楚之前都算回退。这张表就是 `bench/all.py` 的清单（它读的是英文版 DEVELOPING.md），所以新增对照合成要在那张表里加一行；数字因为已知原因变了，也要更新那张表。

### 测量新东西

“踩过的坑”里的规则是这样找出来的，下一条也照这样找：

1. 探针：在一个临时的 Remotion 项目里写一个合成（把 `bench/remotion` 复制到仓库外，在里面 `npm install`），每种情况画在各自的位置，彼此隔开几百像素。两边各渲染一次：`npx remotion still src/index.ts Probe p.png --frame=0 --gl=angle` 和 `target/release/ngm still src/index.ts Probe n.png --frame 0`。`python3 bench/regions.py p.png n.png a=x0,y0,x1,y1 ...` 给出每种情况的差异，以及墨迹落在哪里。
2. 隔离。要弄清某个效果做了什么，把同样的东西不加这个效果再画一遍（另一个合成），然后在 Python 里拟合出从一张到另一张的模型，按通道统计完全相等的比例。按 1:1 画在整像素上，避免重采样；一张包含每个字节值的图（256×256，横竖各一个通道）一次就能拿到一个运算的完整查找表。应当期望完全吻合：吻合 80% 的模型一定在某处错了（单精度还是双精度、截断还是舍入、步骤之间有没有钳制），不是噪声。
3. 读 Chromium 的源码来确定要模拟什么（BSD 许可；可以读，不要抄）：文件以 base64 形式从 `https://chromium.googlesource.com/chromium/src/+/refs/heads/main/<path>?format=TEXT` 获取。Blink 在 `third_party/blink/renderer/`，合成器在 `cc/`，Skia 在 `third_party/skia/`。算数的是 Remotion 的 Chromium 实际怎么做；源码和测量对不上时，以测量为准。
4. 然后把探针做成一个对照合成（放进 `bench/remotion/src/`，在对照表里加一行），并把规则写进英文版的 [Things learned the hard way](DEVELOPING.md#things-learned-the-hard-way)。`bench/media` 要先生成素材（`./make-assets.sh`，需要 ffmpeg）。测速：`python3 bench/run.py`（Remotion 用调优过的参数：`--concurrency=8 --gl=angle`）。机器忙时测的时间是噪声：先看 `uptime`。

## 踩过的坑一览

每条的细节、数字和代码位置见英文版的 [Things learned the hard way](DEVELOPING.md#things-learned-the-hard-way)。下面按主题分组，顺序和英文版不同。

**运行时与脚本**

- React 19 的 reconciler 没有同步的 legacy root，`flush()` 先跑到期的计时器
- ref 拿到的元素，属性和内联样式是活的
- React 会吞掉 `onUncaughtError` 抛出的错误，要自己保存再抛
- 库自己 catch 住的“做不到”照样让这一帧停下（lottie-web 会吞掉每一帧的错误）
- 计时器用虚拟时间，只在帧等待时推进
- `spring()` 阻尼达到临界及以上时，按临界阻尼计算
- QuickJS 没有 `Intl`，用从 Chromium 读出的表来格式化
- 模块解析照面向浏览器的打包器做（`browser` 字段、tsconfig `paths`）
- 模块路径要规范化，同一文件只算一个模块

**排版**

- Taffy 在父节点里排绝对定位盒子，要挪到包含块
- 定位盒子由层叠上下文绘制，不归父节点
- 原版 Taffy 让宽高比压过给定高度，已打补丁
- `width: 100%` 的图片不撑宽按内容定宽的盒子
- 文字要把基线告诉 Taffy
- 行内的盒子（inline-block、图片）先单独排版
- `text-indent` 作用于元素的第一行
- `order` 决定排版和绘制顺序
- 合成的子元素是一列和视频一样大的 flex 项
- 行里的绝对定位盒子照 Blink 放：没给偏移的轴取它在行里的位置；在相对定位的行内元素里按这个元素的框定位
- 浮动由 Taffy 放置，文字在 parley 里逐行绕开：Taffy 把块格式化上下文交给测量函数，每行按它整个高度旁边剩下的宽度来排
- 多栏是把一栏内容切开：断点和优劣照 Blink（`orphans` 不够算违规，`widows` 不够就提前断），平衡照 Blink 先均分再按最小缺口加高；每个盒子画在它所在的那一栏

**文字与字体**

- headless Chromium 的通用字体不是 Chrome 那套，Times、Helvetica、Courier 多 15% ascent
- Chromium 用 `roundf` 取整，一半时远离零
- 断行位置和 Chromium 一致
- `text-wrap` 的 balance 和 pretty（实测）
- 断词连字符照 Blink：行从词中间开始时剩下的部分当新词重新断，段落最后一个词只在它开头的行里断
- 文字装饰线（实测）
- 用关键字定字号的等宽字体更小
- 行高按 CSS 的规则继承
- 行的位置和 Blink 一致，精确到 1/64 px
- 行内元素在 parley 里按页面嵌套
- 行内元素的背景和它自己的文字一样高
- 字形落在 Skia 放的位置：沿行四分之一像素，基线整像素
- 字形栅格化照 macOS 上的 Skia：先加粗轮廓，再弯曲覆盖率
- 可变字体照 Chromium 设置，advance 保留小数
- 竖排是转了 90° 的文字块
- 竖排中的直立字符照 Blink 排
- 全角标点挤压照 Blink（`text-spacing-trim`）
- 字体回退照 macOS 上的 Chromium（CoreText）
- 没有粗体、斜体时照 Chromium 生成伪粗体、伪斜体

**绘制与特效**

- 画得不一样的都不会漏过：`support.rs` 给每个属性分了类
- 写错不等于没实现：先照 Chromium 丢弃无效值
- Vello 的渐变色带从第一个色标开始，要补两端
- 顶层有混合时，先和透明页面混合
- Vello 的每个层都隔离，裁剪层也是，混合时要把裁剪压后
- `background-blend-mode` 只在盒子自己的背景层之间混合，整组隔离
- `backdrop-filter` 是盒子之前画的内容（到背景根为止）复制一份再加滤镜，边缘镜像，转了角度的盒子按自己的坐标轴镜像
- 渐变的过渡提示画成曲线上的九个色标
- `clip-path` 是带路径的裁剪
- 变换列表先在 3D 里相乘，再拍平
- 边框样式（实测）
- 透视中的盒子先平着画，再投影
- `preserve-3d` 拆成平面，从后往前画
- `::before` 和 `::after` 在排版前生成为元素
- 列表标记（实测）
- 盒子自身的不透明度归它的组，文字不重复淡化
- `visibility` 按每段文字算：隐藏的词占位不画，隐藏块里可见的词照画
- Chromium 把盒子对齐到整像素绘制
- 带变换的盒子从整像素开始
- 图片缩放照 Chromium：放大双线性，缩小用逐级减半的副本
- 滤镜在元素自己的空间里计算
- 渐变（实测）：插值、抖动、8 位图层
- CSS 滤镜在 sRGB 编码值上计算，不是线性光
- 曲线展平到 0.05px
- Vello 的工作缓冲区大小固定且不检查，用完要重画

**画布**

- 画布保存为渲染器的节点
- 画布文字（实测）
- 画布上的图片（实测）
- 画布上的视频帧
- 画布的像素可以放上去、读回来（`putImageData`、`getImageData`、`toDataURL`）
- 画布按 Chromium 的合成方式画到页面
- 非 over 的合成层作用于裁剪碰到的每个 16px 瓦片
- 画布的 `width`、`height` 属性是位图尺寸
- 画布的 `filter`（实测）
- 画布的阴影（读源码并实测）
- 画布的图案

**SVG**

- `<svg>` 里的元素也参与层叠
- SVG 的裁剪路径和蒙版作用于组
- 作为图片的 SVG 文件是独立的文档
- SVG 滤镜按原语组合出的效果来识别
- `feTurbulence` 是逐像素算出来的图
- `<pattern>` 是把图块的内容一份份复制出来；长路径只解析一次
- 页面元素上的 SVG 滤镜（`filter: url(#id)`，实测）；模糊两个方向各用各的量
- SVG 文字是一行 span

**音视频与输出**

- 声音照 Remotion 的混法：单声道 -3 dB 进两侧，去掉编码延迟
- 同一文件同时在两处播放，各要一个解码器
- `<OffthreadVideo>` 的帧照 swscale 转换
- `<Video>` 的帧照 Chromium 转换，含色彩管理
- 任意偶数尺寸都能渲染
- 帧率就是合成给的数，按比例交给容器和编码器
- 静帧直接取图，不经过视频帧

**工具**

- Remotion 的 chrome-headless-shell 没有 `--screenshot`，截预览页走 DevTools 协议
- 浏览器会预先开连接却不发数据，预览服务器每个连接一个线程

## 还没做的

- SVG 滤镜：由另一个阴影投出的阴影或发光、内阴影以外的 `arithmetic`、`feTurbulence` 的噪声再做模糊、位移，或和元素自己的画面合在一起（置换贴图、按元素形状裁出的噪声）、给元素自己的画面打光（斜面浮雕）、用元素自己的画面做置换贴图（或一个滤镜里用两张贴图、在发光里做置换）、和元素自己的画面做 normal 以外的混合、不可分离的混合模式（hue、saturation、color、luminosity）、子区域、单独的 `feOffset`、在模糊、位移或阴影之后让透明处变得可见的 `feFuncA`；`<svg>` 里的元素上和其他滤镜串在一起的 SVG 滤镜（`filter: url(#a) blur(2px)`）；两个方向模糊量不同的模糊（`stdDeviation="2 6"`）用作阴影的模糊，或用在旋转了非 90 度整数倍的盒子上；横竖缩放比例不同的盒子上的阴影或发光。都会让渲染停下并报错。
- 画布上：带虚线的 `strokeText`（Vello 不给字形描虚线）；字号或字重相对画布元素而定的字体（`em`、`%`、`larger`、`bolder`），或带 small-caps、stretch、从右到左的文字；画在画布上的 SVG 图片或 ImageBitmap（`drawImage`）、SVG 滤镜（`url()`）、`isPointInPath`，以及 `clip()` 内的 `source-in`、`source-out` 或 `destination-atop`：都会让渲染停下并报错。Chromium 的解码缓存会跨帧保留图片的上传结果（`canvas.js` `uploadFor`）；ngm 每帧都会忘掉，所以在 Chromium 里复用前面帧上传结果的那次绘制，在 ngm 里会按该帧第一次绘制它来画。
- 作用于 `list-item` 的 `counter-reset`、`-increment` 或 `-set`（它们会给列表项重新编号）、`@counter-style`、`content` 里的图片、`::first-line`、`initial-letter`：都会让渲染停下并报错。图片或展开三角形式的列表标记（`list-style-image`）、从右到左、伪元素上的列表标记，以及找不到第一行的列表项外侧的标记（以 flex 盒子或图片开头，或者只有空块的项）也一样。
- 表格里的：标题（caption）、列和列组的背景、实线或 hidden 以外的合并边框、行和单元格的百分比高度、`empty-cells: hide`；会让渲染停下并报错。跨行的单元格比它跨的几行都高时，多出的高度按 Taffy 网格的方式分给这几行，没有对照 Chromium 量过。
- 行内元素里的块不会把行内元素拆开，这个行内元素会按块排版。竖排文字里绝对定位的盒子排在文字后面，不在它在行里本来的位置。
- `subgrid` 和 `masonry`（Taffy 都没有）；会让渲染停下并报错。
- 多栏里的：`column-span: all`、强制分栏、`column-height` 和 `column-wrap`（Multicol 2）、栏里再套多栏或行里的盒子里的多栏、竖排、从右到左；会让渲染停下并报错。flex 盒子、grid 和表格不会跨栏拆开（Blink 会拆），比一栏还高的会报错。跨栏断开的盒子，背景到这一栏的内容结束处为止（Chromium 画到栏底）；一行画到行框外的东西（很高的字形、阴影）在栏的边界被裁掉。
- 超过 168 个色标的渐变（色标存在色带的一行里）；会让渲染停下并报错。
- `text-spacing-trim: space-first` 和 `trim-start`（行首的开括号或开引号要挤压）；会让渲染停下并报错。
- 不是 `auto` 的 `hyphenate-character`；`min-height` 和 `max-height` 里的 `min-content` 等关键字（要先知道盒子的宽度）。都会让渲染停下并报错。
- 日文的 `word-break: keep-all`：ICU4X 会在 々 和小假名之间断开，Chromium 不会。
- `preserve-3d` 里互相穿插的盒子、透视中跑到观察者身后的盒子。
- 跟在同一行文字后面的浮动（Chromium 会从那一行开始放它）、行内元素里的浮动、竖排文字里的浮动；`shape-outside`。都会让渲染停下并报错。浮动画在所在层叠上下文的整个常规流之后，所以被负外边距拉到浮动上面的文字会被盖住；Chromium 是先画浮动再画文字。
- 在层叠上下文里，常规流是逐个盒子画的（先背景，再它的文字）；Chromium 是先画所有块的背景，再画所有文字。只有后面的块盖住前面的文字时两者才不同。
- 同类特效层没有合并成一次 dispatch。
- 其他平台。
