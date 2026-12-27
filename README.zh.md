<div align="center">

<img src="docs/assets/logo.svg" alt="oriondocs" width="96" height="96">

# OrionDocs

**中文** | [English](README.md)

基于 [OrionML](https://github.com/UntilMarsAgain/orionml) 的静态站点生成器。

[![License: MIT](https://img.shields.io/badge/License-MIT-blue)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-2024_edition-F74C00?logo=rust&logoColor=white)
![Version](https://img.shields.io/crates/v/oriondocs.svg)
![Form](https://img.shields.io/badge/form-CLI-black)
![AI](https://img.shields.io/badge/AI-assisted-8B5CF6)

</div>

## 🚀 快速上手

从 crates.io 安装：

```bash
cargo install oriondocs
```

或从源码安装：

```bash
git clone https://github.com/UntilMarsAgain/oriondocs.git
cd oriondocs
cargo install --path .
```

创建一个站点并本地预览：

```bash
oriondocs init 我的站点 --name 我的站点
cd 我的站点
oriondocs new 指南/入门 --title 入门
oriondocs build
oriondocs serve
```

预览本仓库的文档站（`docs/`）：

```bash
oriondocs -C docs serve
```

## ⌨️ 命令一览

| 命令 | 作用 |
| --- | --- |
| `oriondocs init [目录] [--name 名字]` | 创建项目骨架：`oriondocs.toml`、`pages/`、`templates/`、`assets/`、`template.html` |
| `oriondocs new [--title 标题] <页名>` | 在 `pages/` 下新建 `.orionml` 页面；页名可带子目录 |
| `oriondocs build` | 把 `pages/` 渲染为静态站点，写入配置的 `build_dir`（默认 `build/`） |
| `oriondocs serve` | 本地预览：自动重建并刷新浏览器 |
| `oriondocs repair` | 恢复内建的 `template.html`、CSS 与 JS，原有文件改名为 `.bak` |

全局选项：`-C, --dir <目录>` 在指定目录执行，`-d, --debug` 输出 DEBUG 日志。

### build 选项

| 选项 | 作用 |
| --- | --- |
| `--jobs <N>` | 并行渲染线程数；`0` = 按 CPU 核数，`1` = 单线程 |
| `--strict` | 有红链就算失败（退出码非零） |
| `--builtin` | 内建模式：不读站点里的 `template.html` / 自定义 CSS / JS，全部使用内建版本 |
| `--external-script <cdn\|none>` | mermaid / math / 代码高亮前端脚本的加载方式；默认 `cdn`，`none` 为不加载 |
| `--clean` | 兼容开关：`build` 现在总是先清空目标目录，失败时不动旧站点 |

### serve 选项

| 选项 | 作用 |
| --- | --- |
| `-p, --port <端口>` | 监听端口；默认 `8888`，被占用时自动向上探测；`0` 让系统挑选 |
| `--host <地址>` | 监听地址；默认 `127.0.0.1`，容器外访问可写 `0.0.0.0` |
| `--builtin` | 内建模式：全部使用内建外壳与前端资源 |

## ⚙️ 配置一览

配置文件是项目根目录的 `oriondocs.toml`，字段扁平，详见 `oriondocs init` 生成的示例配置。

| 字段 | 默认 / 必填 | 说明 |
| --- | --- | --- |
| `site_name` | 必填 | 站点名称，进入 `<title>`（`页面名 —— 站点名`） |
| `site_description` | 可选 | 站点描述，进入 `<meta name="description">` |
| `lang` | 可选 | 站点语言，进入 `<html lang>` |
| `base_url` | 可选 | 站点绝对地址，用于生成 `<link rel="canonical">`；本地预览可不填 |
| `repo_url` | 可选 | 仓库地址 |
| `favicon` | 可选 | 标签页图标，相对项目根 |
| `logo` | 可选 | 顶栏标识，相对项目根 |
| `footer` | 可选 | 底栏内容，可使用 OrionML 格式书写 |
| `pages_dir` | 必填 | 页面目录，默认骨架为 `pages` |
| `templates_dir` | 必填 | 模板页目录，默认骨架为 `templates` |
| `build_dir` | 必填 | 构建输出目录，默认骨架为 `build` |
| `index` | 必填 | 首页页键，这一页落在站点根的 `index.html` |
| `override_dir` | 可选 | 构建完成后覆盖到产物目录的额外文件目录 |
| `max_template_depth` | `64` | 用户模板最多嵌套层数 |
| `theme` | `system` | 页面主题：`light`、`dark`、`system` |
| `theme_color` | `#2f6fd0` | 顶栏主题色，文字颜色自动适配明暗 |
| `extra_css` / `extra_js` | 空 | 按顺序附加的样式与脚本 |
| `nav` | 空 | 导航栏，支持字符串、表项与带 `children` 的下拉菜单 |
| `toc` | 不生成 | 目录页在导航栏的显示名；不提供则不生成目录页 |
| `interwiki` | 空 | 跨站链接命名空间；`[interwiki]` 把前缀映射到 URL 模板（`$1` 会被页面名替换） |

## ✏️ 附录

- [mdpp](https://github.com/UntilMarsAgain/mdpp)是本项目的早期实验版本。
- [OrionML](https://github.com/UntilMarsAgain/orionml)是本项目使用的标记语言

<div align="center">

<img src="docs/assets/logo.svg" alt="oriondocs" width="28" height="28">

oriondocs · 用 OrionML 搭建你的站点

[OrionML](https://github.com/UntilMarsAgain/orionml) · MIT License

</div>
