# oriondocs

基于 [OrionML](https://github.com/UntilMarsAgain/orionml) 的静态站点生成器。

## 功能

- `oriondocs init [目录] [--name 名称]`：创建项目骨架（`oriondocs.toml`、`pages/`、`templates/`、`assets/`、`template.html`）
- `oriondocs new <页名> [--title 标题]`：在 `pages/` 下新建 `.orionml` 页面
- `oriondocs build [--jobs N] [--strict] [--builtin] [--external-script cdn|none]`：构建静态站点到 `build/`
- `oriondocs serve [--port 端口] [--host 地址] [--builtin]`：本地预览，改动后自动重建并刷新浏览器；默认 8888，被占用时自动向上探测空闲端口（`--port 0` 交给系统挑选）
- `oriondocs repair`：恢复内建的 `template.html` 与前端资源（旧文件备份为 `.bak`）

全局选项：`-C, --dir <目录>` 在指定目录执行，`-d, --debug` 输出调试日志。

## 页面与模板

- 页面：`pages/` 下的 `*.orionml`，目录层级即页面路径；首页由 `oriondocs.toml` 的 `index` 指定。
- 模板页：`templates/` 下的 `*.orionml`，通过 `::名字` 调用，叠加在 OrionML 标准库模板之上。
- 站内链接：`[[页名]]` / `[[路径|显示文字]]`，解析为相对地址；找不到的目标渲染为红链并写入构建报告。
- 资源：页面同目录下的本地图片等相对资源会收集到 `build/assets/` 并自动改写地址。

## 配置

配置文件为项目根目录的 `oriondocs.toml`，包含站点名称、描述、语言、`base_url`、`repo_url`、
`favicon`、`logo`、`footer`、目录配置、`theme`、`theme_color`、`extra_css`、`extra_js`、
`nav`（支持多级/下拉导航）和 `toc`（自动生成的页面清单页）等字段。详见 `oriondocs init` 生成的示例配置。

## 开发

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
```
