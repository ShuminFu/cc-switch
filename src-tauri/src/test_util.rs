//! 测试专用工具（REF-17）：同步测试中驱动已改为 async 的服务层函数。

/// `future.wait()` == `futures::executor::block_on(future)`，仅限测试代码使用
pub(crate) trait BlockOnExt: std::future::Future + Sized {
    fn wait(self) -> Self::Output {
        futures::executor::block_on(self)
    }
}

impl<F: std::future::Future> BlockOnExt for F {}
