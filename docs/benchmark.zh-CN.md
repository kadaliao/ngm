# 性能对比

[English](benchmark.md) · **简体中文**

这一页讲 ngm 渲染有多快、占用多少机器资源，以及画面和 Remotion 有多接近。所有数字都在同一台机器上测得：Apple M2（8 核），macOS 27.3，Remotion 4.0.549，2026 年 12 月。

- [场景](#场景)
- [速度](#速度)
- [CPU 和内存](#cpu-和内存)
- [文件大小和画质](#文件大小和画质)
- [速度之外](#速度之外)
- [画面](#画面)
- [测法](#测法)
- [自己跑一遍](#自己跑一遍)

## 场景

两个场景，各 20 秒，1920×1080，30 fps，整帧加了成片调色（对比度、饱和度、暗角）：

- **cards**（轻）：一个带动态光晕的标题，三张带投影和实时柱状图的卡片，一行说明文字。
- **dense**（重）：一层强模糊下的五大块色块，24 张带投影、脉动的卡片，实时数字和进度条，150 个粒子，一个发光的标题。

每个场景都写了两遍，布局、动作和时间完全相同：

- 一遍是 Remotion 项目 [`bench/remotion`](../bench/remotion) 里的 React 和 CSS（`Cards.tsx`、`Dense.tsx`：`box-shadow`、`text-shadow`、`filter: blur()`、CSS 渐变）。Remotion 渲染它，ngm 也原样渲染它：如果你手上有 Remotion 项目，要看的就是这组对比。
- 一遍用 ngm 自己的绘图 API `ngm/draw`（[`bench/cards.ts`](../bench/cards.ts)、[`bench/dense.ts`](../bench/dense.ts)）：没有 React，也没有排版，所以反映的是渲染器本身的开销。

Remotion 跑两种设置：**默认设置**，以及**调优后**的设置：在这台机器上它最快的设置是 8 个标签页加 `--gl=angle`（让 Chromium 在 GPU 上绘制），耗时减半甚至更多。调优后的运行还改用 PNG 截帧而不是 JPEG，这样两个渲染器在编码前都没有画质损失（这对 Remotion 不增加耗时）。ngm 用默认设置。

## 速度

渲染 20 秒 1080p（600 帧）的实际耗时，5 次取中位数：

| | 编码器 | cards | dense |
|---|---|---:|---:|
| **ngm，渲染 Remotion 项目** | x264 veryfast，CRF 18 | **2.1 秒** | **4.1 秒** |
|  | VideoToolbox，8 Mbit/s | **3.2 秒** | **3.2 秒** |
|  | hybrid（两者同时） | **1.8 秒** | **2.9 秒** |
| ngm，用绘图 API | x264 veryfast，CRF 18 | 2.1 秒 | 3.1 秒 |
|  | VideoToolbox，8 Mbit/s | 3.1 秒 | 3.1 秒 |
|  | hybrid（两者同时） | 1.9 秒 | 2.7 秒 |
| Remotion（调优） | x264 veryfast，CRF 18 | 8.1 秒 | 11.3 秒 |
|  | VideoToolbox，8 Mbit/s | 7.1 秒 | 10.8 秒 |
| Remotion（默认） | x264 medium，CRF 18 | 14.8 秒 | 34.9 秒 |

用同一个编码器渲染同一个 Remotion 项目，用 x264 时 ngm 的速度是调优后 Remotion 的 3.9 倍和 2.7 倍（cards、dense），用 VideoToolbox 时是 2.3 倍和 3.4 倍。和 Remotion 的默认设置比，是 7.1 倍和 8.5 倍。用 ngm 绘图 API 写的场景，速度是调优后 Remotion 的 3.9 倍和 3.6 倍。

Remotion 的每个耗时里都有一笔固定开销：启动（打开浏览器和标签页）要 2.2 秒，这是渲染单独一帧测得的；ngm 存一帧静帧从头到尾只要 0.1 秒。视频越长，倍数越接近按每秒帧数算的倍数。

以上是 ngm 的默认设置。加上 `--exact` 时，颜色滤镜和渐变完全照 Chromium 的画法画（不加时这些地方差一个色阶左右，满分 255，见[画面](#画面)），用 VideoToolbox 渲染 Remotion 项目要 5.5 秒和 5.9 秒，默认是 3.2 秒和 3.2 秒。两个场景都在整帧上加了颜色滤镜，这正是精确模式最费时间的地方。

## CPU 和内存

用 [`bench/resources.py`](../bench/resources.py) 在 dense 场景上测，每种配置跑一次：

| | 编码器 | CPU 时间 | 内存峰值 |
|---|---|---:|---:|
| **ngm，渲染 Remotion 项目** | x264 | 26.0 秒 | 0.8 GB |
|  | VideoToolbox | 6.6 秒 | 0.4 GB |
| ngm，用绘图 API | x264 | 21.4 秒 | 1.0 GB |
|  | VideoToolbox | 2.2 秒 | 0.7 GB |
| Remotion（调优） | x264 | 47.8 秒 | 3.5 GB |
|  | VideoToolbox | 30.1 秒 | 3.3 GB |
| Remotion（默认） | x264 | 149.7 秒 | 2.8 GB |

cards 场景上渲染 Remotion 项目：ngm 的 CPU 时间是 12.7 秒和 2.2 秒（x264、VideoToolbox），调优后的 Remotion 是 29.2 秒和 22.8 秒；内存峰值 1.0 GB 和 0.7 GB，Remotion 是 2.4 GB 和 2.0 GB。

- **CPU。** 绘制、特效和颜色转换都在 GPU 上做，帧不经拷贝直接交给编码器；用硬件编码器时，留给 CPU 的主要是 React 和页面排版。在重场景上大约只占八个核心里的两个，渲染的同时可以照常干别的，也可以同时渲染好几个视频。
- **内存**是 `phys_footprint` 的峰值，在 Apple 芯片上包含 GPU 内存。ngm 的内存大部分是 GPU 的（渲染 cards 到一半时，625 MB 里有 520 MB）。三个画帧线程各有一份：帧本身、绘制和模糊特效图层用的纹理，以及 Vello 的工作缓冲区。缓冲区起步约 22 MB，只有某一帧需要更多时才会变大。

## 文件大小和画质

文件大小和 PSNR（和同一渲染器的近无损渲染比，见[测法](#测法)）：

| | 编码器 | cards | dense |
|---|---|---:|---:|
| ngm，渲染 Remotion 项目 | x264 veryfast，CRF 18 | 2.3 MB, 53.6 dB | 11.7 MB, 47.3 dB |
|  | VideoToolbox，8 Mbit/s | 9.2 MB, 56.0 dB | 19.0 MB, 48.4 dB |
|  | hybrid | 5.2 MB, 54.2 dB | 15.7 MB, 47.8 dB |
| ngm，用绘图 API | x264 veryfast，CRF 18 | 2.2 MB, 53.9 dB | 11.6 MB, 47.2 dB |
|  | VideoToolbox，8 Mbit/s | 8.6 MB, 56.7 dB | 19.0 MB, 48.3 dB |
|  | hybrid | 5.6 MB, 54.9 dB | 15.6 MB, 47.7 dB |
| Remotion（调优） | x264 veryfast，CRF 18 | 1.9 MB, 52.5 dB | 11.5 MB, 46.8 dB |
|  | VideoToolbox，8 Mbit/s | 14.1 MB, 55.6 dB | 19.9 MB, 48.1 dB |
| Remotion（默认） | x264 medium，CRF 18 | 2.4 MB, 49.7 dB | 11.1 MB, 47.2 dB |

## 速度之外

| | ngm | Remotion |
|---|---|---|
| 安装内容 | 一个 25 MB 的可执行文件 | 超过 700 MB 的 `node_modules`，其中 459 MB 是 Chrome Headless Shell |
| 单独一帧 | 0.1 秒（`ngm still`，存成 PNG） | 约 2.2 秒（渲染一帧的视频） |
| 颜色标记 | BT.709，高清视频的标准 | 默认不带（加 `--color-space=bt709` 才有） |
| 许可证 | MIT 或 Apache-2.0，谁都能用 | 源码可见（source-available）：个人、非营利组织和不超过三人的公司免费；规模更大的营利公司需要购买公司许可 |

Remotion 有而 ngm 没有的：完整的 Web 平台（全部 CSS、需要 DOM 的包、`<canvas>` 上的图案和阴影、Lottie、WebGL），它的其他 `@remotion/*` 包，完整的 Studio，云端渲染，其他平台和编码格式，以及多年的生产环境使用经验。ngm 能画的是 Web 平台里[支持范围](support.zh-CN.md)列出的那部分，遇到其他东西会停下并报错。

## 画面

ngm 逐帧对照 Chromium（Remotion 渲染用的那个）检查：56 个测试合成，每个专门画一类内容（文字、边框、混合模式、3D、画布、视频……），逐种情况画出，两边各渲染一遍，再逐像素比较，用来查错位、缺东西、颜色不对。目标不是和 Chromium 逐像素一致：差一个色阶（满分 255）就能快不少的地方，ngm 选快。所有 56 个合成的平均差都在 1.4/255 以内（用 `--exact` 时在 1.1 以内），多数在 0.3 以内。每个合成当前的数字在 [DEVELOPING.md 里的表](DEVELOPING.md#checking-against-chromium)里（这张表只有英文版），哪个数字一变就会更新；哪个测试覆盖什么，见[支持范围](support.zh-CN.md#测试)。

两个测速场景本身：ngm 渲染 Cards 项目和 Remotion 的平均差是 1.01/255，Dense 是 1.34/255；用 `--exact` 时是 0.41 和 0.92。

## 测法

- 计的是整条命令从启动到写完 MP4 的实际耗时，取 5 次运行的中位数；各配置交替运行，机器忙的时候对所有配置的影响一样。
- 测试时机器并不空闲，还有别的任务在跑（结束时负载最高到 8）。这对两个渲染器都有影响；同一配置各次运行之间相差在 35% 以内。
- PSNR 是拿每个输出和同一渲染器的近无损渲染（CRF 1；Remotion 用 PNG 截帧）比较：ngm 和 Chromium 的文字抗锯齿方式不同，两边的像素不能直接拿来比编码画质。Remotion 默认设置在 cards 上得分较低，主要是因为用了 JPEG 截帧。
- 两行硬件编码都向 VideoToolbox 要 8 Mbit/s；比较时要把文件大小和 PSNR 放在一起看。
- 内存峰值是整个进程树 `phys_footprint` 总和的最大值（Remotion 的进程树包括 Node、所有 Chromium 进程和 ffmpeg），在 Apple 芯片上它包含 GPU 内存；CPU 时间是整个进程树的总和。两者都是每 30 毫秒采样一次，所以是下限。
- 场景里没有胶片颗粒，因为 CSS 做不出来；颗粒会让视频难编码得多，只让一边有颗粒不公平。

## 自己跑一遍

```sh
cargo build --release
(cd bench/remotion && npm install)
python3 bench/run.py --scene cards          # 或 dense；还有 --runs N、--only ngm|project|remotion
python3 bench/resources.py --scene cards    # CPU 时间和内存峰值；dense 也要跑
python3 bench/chart.py                      # README 里的图表，取最近几次运行的结果
python3 bench/docs.py                       # 本页和它的英文版
```

`run.py` 和 `resources.py` 会打印出和上面类似的表格，详细数据保存在 `out/bench/<scene>/`；加了 `--only` 时，其余配置沿用上一次的结果。`docs.py` 用这些数据和 DEVELOPING.md 里的对比表生成本页，文字来自 `bench/docs/` 里的模板。
