import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./index.css";

// 同一份前端资源会打进不同平台的安装包，挂载前按实际宿主选择文字样式。
if (navigator.userAgent.includes("Windows NT")) {
  document.documentElement.dataset.platform = "windows";
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
