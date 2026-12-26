# tools/
> L2 | 父级 [项目](../AGENTS.md)

- build.rs Windows 编译时将应用图标嵌入 EXE。
- map.ico Windows 多尺寸折页图标，由根目录 app-icon.svg 转出，包含 16、24、32、48、64、128 和 256 像素。
- map.png Linux 启动器和非 Mac 窗口共用的 256 像素折页图标，来自 app-icon.svg。
- package.py 以各平台的成品验证版本和历史回退，生成依赖声明、ZIP 或 DEB 与校验值。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
