# 贡献指南

## 分支约定

- `main`：稳定分支，只接受从 `dev` 合并的代码，并与已发布的 Release 对应。
- `dev`：日常开发分支，新功能与修复都在此提交。

## 开发流程

```bash
git checkout dev
git pull --ff-only origin dev

# 修改代码后验证
npm install
npm test
node --check src/app.js

git add .
git commit -m "feat: ..."
git push origin dev
```

推送 `dev` 或创建合并到 `main` 的 Pull Request 时，`.github/workflows/ci.yml` 会自动执行测试与前端脚本语法检查。

## 合并与发布

1. 功能开发完成后，将 `dev` 合并到 `main`（推荐通过 Pull Request）。
2. 在 `main` 上更新版本号：
   - `package.json` / `package-lock.json`
   - `src-tauri/Cargo.toml` / `src-tauri/Cargo.lock`
   - `src-tauri/tauri.conf.json`
3. 在 `main` 上创建并推送版本 tag：

   ```bash
   git checkout main
   git pull --ff-only origin main
   git tag -a vX.Y.Z -m "vX.Y.Z"
   git push origin vX.Y.Z
   ```

4. GitHub Actions 的 `.github/workflows/build.yml` 会自动构建 macOS arm64/x64、Windows x64/ARM64、Linux x64/ARM64 产物并创建 GitHub Release；产物文件名均包含系统与架构。
